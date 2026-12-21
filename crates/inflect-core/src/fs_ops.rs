use std::fs;
use std::io;
#[cfg(windows)]
use std::io::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const WIN32_ERROR_ACCESS_DENIED: i32 = 5;
const WIN32_ERROR_SHARING_VIOLATION: i32 = 32;
const WIN32_ERROR_LOCK_VIOLATION: i32 = 33;

/// Bounded retry delays in milliseconds for transient Windows file sharing errors
/// on background/model operations (9 sleeps across 10 attempts, 510 ms total).
pub const WINDOWS_SHARING_RETRY_DELAYS_MS: &[u64] = &[10, 20, 30, 40, 50, 60, 75, 100, 125];

/// Short retry schedule in milliseconds for engine-thread atomic JSON saves so sharing
/// contention cannot stall hotkey handling (2 sleeps across 3 attempts, 30 ms total).
pub const WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS: &[u64] = &[10, 20];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FsRetryOutcome {
    Recovered,
    GaveUp,
}

impl FsRetryOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Recovered => "recovered",
            Self::GaveUp => "gave_up",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FsRetryReport {
    pub op: &'static str,
    pub outcome: FsRetryOutcome,
    pub attempts: usize,
    pub total_wait_ms: u64,
    pub win32_error: Option<i32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FsRetryStats {
    pub recovered_count: u64,
    pub gave_up_count: u64,
    pub total_attempts: u64,
    pub total_wait_ms: u64,
}

struct FsRetryCounters {
    recovered_count: AtomicU64,
    gave_up_count: AtomicU64,
    total_attempts: AtomicU64,
    total_wait_ms: AtomicU64,
}

impl FsRetryCounters {
    const fn new() -> Self {
        Self {
            recovered_count: AtomicU64::new(0),
            gave_up_count: AtomicU64::new(0),
            total_attempts: AtomicU64::new(0),
            total_wait_ms: AtomicU64::new(0),
        }
    }

    #[cfg(any(windows, test))]
    fn record(&self, report: &FsRetryReport) {
        match report.outcome {
            FsRetryOutcome::Recovered => {
                self.recovered_count.fetch_add(1, Ordering::Relaxed);
            }
            FsRetryOutcome::GaveUp => {
                self.gave_up_count.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.total_attempts
            .fetch_add(report.attempts as u64, Ordering::Relaxed);
        self.total_wait_ms
            .fetch_add(report.total_wait_ms, Ordering::Relaxed);
    }

    fn snapshot(&self) -> FsRetryStats {
        FsRetryStats {
            recovered_count: self.recovered_count.load(Ordering::Relaxed),
            gave_up_count: self.gave_up_count.load(Ordering::Relaxed),
            total_attempts: self.total_attempts.load(Ordering::Relaxed),
            total_wait_ms: self.total_wait_ms.load(Ordering::Relaxed),
        }
    }
}

static GLOBAL_RETRY_COUNTERS: FsRetryCounters = FsRetryCounters::new();

/// Returns cumulative counts of Windows file sharing retries observed in this process.
pub fn fs_retry_stats() -> FsRetryStats {
    GLOBAL_RETRY_COUNTERS.snapshot()
}

pub fn format_fs_retry_report(report: &FsRetryReport) -> String {
    match report.win32_error {
        Some(code) => format!(
            "event=fs.retry op={} outcome={} attempts={} total_wait_ms={} win32_error={code}",
            report.op,
            report.outcome.as_str(),
            report.attempts,
            report.total_wait_ms
        ),
        None => format!(
            "event=fs.retry op={} outcome={} attempts={} total_wait_ms={} win32_error=none",
            report.op,
            report.outcome.as_str(),
            report.attempts,
            report.total_wait_ms
        ),
    }
}

#[cfg(windows)]
fn record_fs_retry(report: FsRetryReport) {
    GLOBAL_RETRY_COUNTERS.record(&report);
    let line = format_fs_retry_report(&report);
    let _ = writeln!(io::stderr(), "{line}");
}

/// Returns `true` when `err` represents a transient Windows sharing, lock, or
/// delete-pending access error worth retrying briefly.
pub fn is_windows_sharing_error(err: &io::Error) -> bool {
    match err.raw_os_error() {
        Some(
            WIN32_ERROR_ACCESS_DENIED | WIN32_ERROR_SHARING_VIOLATION | WIN32_ERROR_LOCK_VIOLATION,
        ) => true,
        Some(_) => false,
        None => err.kind() == io::ErrorKind::PermissionDenied,
    }
}

/// Runs `op`, retrying on Windows sharing errors using [`WINDOWS_SHARING_RETRY_DELAYS_MS`].
/// Stops immediately on success or on any non-sharing error, and never sleeps after the
/// final attempt.
pub fn retry_windows_sharing<T, Op, Sleep>(op: Op, sleep: Sleep) -> io::Result<T>
where
    Op: FnMut() -> io::Result<T>,
    Sleep: FnMut(Duration),
{
    retry_windows_sharing_with_delays("fs", WINDOWS_SHARING_RETRY_DELAYS_MS, op, sleep, |_| {})
}

/// Runs `op`, retrying on Windows sharing errors using `delays_ms`. Invokes `on_report`
/// whenever at least one retry occurred or when a sharing error exhausts `delays_ms`.
pub fn retry_windows_sharing_with_delays<T, Op, Sleep, Report>(
    op_name: &'static str,
    delays_ms: &[u64],
    mut op: Op,
    mut sleep: Sleep,
    mut on_report: Report,
) -> io::Result<T>
where
    Op: FnMut() -> io::Result<T>,
    Sleep: FnMut(Duration),
    Report: FnMut(FsRetryReport),
{
    let mut delays = delays_ms.iter().copied();
    let mut attempts: usize = 0;
    let mut total_wait_ms: u64 = 0;
    let mut last_win32_error: Option<i32> = None;

    loop {
        attempts += 1;
        match op() {
            Ok(value) => {
                if attempts > 1 {
                    on_report(FsRetryReport {
                        op: op_name,
                        outcome: FsRetryOutcome::Recovered,
                        attempts,
                        total_wait_ms,
                        win32_error: last_win32_error,
                    });
                }
                return Ok(value);
            }
            Err(err) if is_windows_sharing_error(&err) => {
                let code = err.raw_os_error();
                last_win32_error = code;
                let Some(delay_ms) = delays.next() else {
                    on_report(FsRetryReport {
                        op: op_name,
                        outcome: FsRetryOutcome::GaveUp,
                        attempts,
                        total_wait_ms,
                        win32_error: code,
                    });
                    return Err(err);
                };
                sleep(Duration::from_millis(delay_ms));
                total_wait_ms = total_wait_ms.saturating_add(delay_ms);
            }
            Err(err) => {
                if attempts > 1 {
                    on_report(FsRetryReport {
                        op: op_name,
                        outcome: FsRetryOutcome::GaveUp,
                        attempts,
                        total_wait_ms,
                        win32_error: err.raw_os_error().or(last_win32_error),
                    });
                }
                return Err(err);
            }
        }
    }
}

/// Renames `from` over `to`. On Windows, retries briefly on sharing errors caused by
/// antivirus scanners or readers without `FILE_SHARE_DELETE` (up to 510 ms).
pub fn rename_replacing(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        retry_windows_sharing_with_delays(
            "rename",
            WINDOWS_SHARING_RETRY_DELAYS_MS,
            || fs::rename(from, to),
            std::thread::sleep,
            record_fs_retry,
        )
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

/// Renames `from` over `to` using the short (~30 ms) Windows retry budget suitable for
/// latency-sensitive threads such as the engine actor.
pub fn rename_replacing_short(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        retry_windows_sharing_with_delays(
            "rename_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || fs::rename(from, to),
            std::thread::sleep,
            record_fs_retry,
        )
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

/// Removes `path`. On Windows, retries briefly on sharing errors caused by antivirus
/// scanners or readers without `FILE_SHARE_DELETE` (up to 510 ms).
pub fn remove_file_retrying(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        retry_windows_sharing_with_delays(
            "remove",
            WINDOWS_SHARING_RETRY_DELAYS_MS,
            || fs::remove_file(path),
            std::thread::sleep,
            record_fs_retry,
        )
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(path)
    }
}

/// Removes `path` using the short (~30 ms) Windows retry budget suitable for
/// latency-sensitive threads such as the engine actor.
pub fn remove_file_retrying_short(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        retry_windows_sharing_with_delays(
            "remove_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || fs::remove_file(path),
            std::thread::sleep,
            record_fs_retry,
        )
    }
    #[cfg(not(windows))]
    {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    // Failure modes covered:
    // 1. Windows sharing errors (os error 5, 32, 33) or PermissionDenied without an OS code are not retried.
    // 2. Non-sharing errors (NotFound, AlreadyExists, DiskFull, etc.) waste time retrying instead of failing immediately.
    // 3. Retry loop sleeps after the final failed attempt, exceeds the bounded schedule, or loses the final error.
    // 4. Retry loop keeps retrying after a sharing error turns into a non-sharing error (e.g. NotFound).
    // 5. Retry loop returns an error even when a later attempt succeeds within the retry budget.
    // 6. Short schedule for engine-thread writes stalls longer than ~30 ms, or full 510 ms schedule shrinks.
    // 7. Retry reporting fires on first-attempt success/non-sharing failure, or drops attempts/wait/Win32 code
    //    when a retry recovers or gives up.

    #[test]
    fn classifies_only_windows_sharing_errors_as_retryable() {
        for code in [
            WIN32_ERROR_ACCESS_DENIED,
            WIN32_ERROR_SHARING_VIOLATION,
            WIN32_ERROR_LOCK_VIOLATION,
        ] {
            let err = io::Error::from_raw_os_error(code);
            assert!(
                is_windows_sharing_error(&err),
                "expected raw os error {code} to be retryable"
            );
        }
        assert!(is_windows_sharing_error(&io::Error::new(
            io::ErrorKind::PermissionDenied,
            "access denied"
        )));

        for code in [2, 3, 17, 80, 87, 112, 145, 183] {
            let err = io::Error::from_raw_os_error(code);
            assert!(
                !is_windows_sharing_error(&err),
                "raw os error {code} must not be retried"
            );
        }
        for kind in [
            io::ErrorKind::NotFound,
            io::ErrorKind::AlreadyExists,
            io::ErrorKind::InvalidInput,
            io::ErrorKind::Other,
        ] {
            let err = io::Error::new(kind, "non-sharing");
            assert!(
                !is_windows_sharing_error(&err),
                "ErrorKind::{kind:?} must not be retried"
            );
        }
    }

    #[test]
    fn retry_succeeds_without_sleeping_on_first_attempt() {
        let mut attempts = 0usize;
        let mut slept = Vec::new();
        let value = retry_windows_sharing(
            || {
                attempts += 1;
                Ok::<_, io::Error>(42)
            },
            |d| slept.push(d),
        )
        .expect("immediate success");
        assert_eq!(value, 42);
        assert_eq!(attempts, 1);
        assert!(slept.is_empty());
    }

    #[test]
    fn retry_fails_immediately_on_non_sharing_error() {
        let mut attempts = 0usize;
        let mut slept = Vec::new();
        let err = retry_windows_sharing(
            || {
                attempts += 1;
                Err::<(), _>(io::Error::new(io::ErrorKind::NotFound, "gone"))
            },
            |d| slept.push(d),
        )
        .expect_err("non-sharing error");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(attempts, 1);
        assert!(slept.is_empty());
    }

    #[test]
    fn retry_recovers_after_transient_sharing_errors() {
        let mut outcomes: VecDeque<io::Result<&'static str>> = VecDeque::from([
            Err(io::Error::from_raw_os_error(WIN32_ERROR_SHARING_VIOLATION)),
            Err(io::Error::from_raw_os_error(WIN32_ERROR_ACCESS_DENIED)),
            Err(io::Error::from_raw_os_error(WIN32_ERROR_LOCK_VIOLATION)),
            Ok("replaced"),
        ]);
        let mut slept = Vec::new();

        let result = retry_windows_sharing(
            || outcomes.pop_front().expect("outcome"),
            |d| slept.push(d.as_millis() as u64),
        )
        .expect("should succeed on 4th attempt");

        assert_eq!(result, "replaced");
        assert_eq!(slept, &WINDOWS_SHARING_RETRY_DELAYS_MS[..3]);
    }

    #[test]
    fn retry_stops_immediately_when_sharing_error_becomes_non_sharing() {
        let mut outcomes: VecDeque<io::Result<()>> = VecDeque::from([
            Err(io::Error::from_raw_os_error(WIN32_ERROR_SHARING_VIOLATION)),
            Err(io::Error::new(io::ErrorKind::NotFound, "target deleted")),
        ]);
        let mut slept = Vec::new();

        let err = retry_windows_sharing(
            || outcomes.pop_front().expect("outcome"),
            |d| slept.push(d.as_millis() as u64),
        )
        .expect_err("must stop on NotFound");

        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(slept, &[WINDOWS_SHARING_RETRY_DELAYS_MS[0]]);
    }

    #[test]
    fn retry_bounds_attempts_and_total_backoff_on_persistent_sharing_error() {
        let mut attempts = 0usize;
        let mut slept = Vec::new();

        let err = retry_windows_sharing(
            || {
                attempts += 1;
                Err::<(), _>(io::Error::from_raw_os_error(WIN32_ERROR_SHARING_VIOLATION))
            },
            |d| slept.push(d.as_millis() as u64),
        )
        .expect_err("persistent sharing error must eventually fail");

        assert_eq!(err.raw_os_error(), Some(WIN32_ERROR_SHARING_VIOLATION));
        assert_eq!(attempts, WINDOWS_SHARING_RETRY_DELAYS_MS.len() + 1);
        assert_eq!(slept, WINDOWS_SHARING_RETRY_DELAYS_MS);
        let total_ms: u64 = slept.iter().sum();
        assert_eq!(total_ms, 510);
    }

    #[test]
    fn short_schedule_stays_around_30ms_and_records_recovered_and_gave_up_reports() {
        let short_total: u64 = WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS.iter().sum();
        assert_eq!(short_total, 30);

        let counters = FsRetryCounters::new();

        // 1. Immediate success emits no report.
        let mut reports = Vec::new();
        retry_windows_sharing_with_delays(
            "rename_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || Ok::<_, io::Error>(()),
            |_| {},
            |r| reports.push(r),
        )
        .expect("immediate ok");
        assert!(reports.is_empty());

        // 2. Immediate non-sharing failure emits no report.
        let _ = retry_windows_sharing_with_delays(
            "remove_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || Err::<(), _>(io::Error::new(io::ErrorKind::NotFound, "missing")),
            |_| {},
            |r| reports.push(r),
        );
        assert!(reports.is_empty());

        // 3. Recovery after one sharing violation records attempts, wait, and Win32 code.
        let mut outcomes: VecDeque<io::Result<()>> = VecDeque::from([
            Err(io::Error::from_raw_os_error(WIN32_ERROR_SHARING_VIOLATION)),
            Ok(()),
        ]);
        let mut slept = Vec::new();
        retry_windows_sharing_with_delays(
            "rename_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || outcomes.pop_front().unwrap(),
            |d| slept.push(d.as_millis() as u64),
            |r| {
                counters.record(&r);
                reports.push(r);
            },
        )
        .expect("recovers on second attempt");
        assert_eq!(slept, &[10]);
        assert_eq!(
            reports,
            vec![FsRetryReport {
                op: "rename_short",
                outcome: FsRetryOutcome::Recovered,
                attempts: 2,
                total_wait_ms: 10,
                win32_error: Some(WIN32_ERROR_SHARING_VIOLATION),
            }]
        );
        assert_eq!(
            format_fs_retry_report(&reports[0]),
            "event=fs.retry op=rename_short outcome=recovered attempts=2 total_wait_ms=10 win32_error=32"
        );

        // 4. Exhausting the short schedule caps at 30 ms and records gave_up.
        reports.clear();
        slept.clear();
        let err = retry_windows_sharing_with_delays(
            "rename_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || Err::<(), _>(io::Error::from_raw_os_error(WIN32_ERROR_ACCESS_DENIED)),
            |d| slept.push(d.as_millis() as u64),
            |r| {
                counters.record(&r);
                reports.push(r);
            },
        )
        .expect_err("exhausts short schedule");
        assert_eq!(err.raw_os_error(), Some(WIN32_ERROR_ACCESS_DENIED));
        assert_eq!(slept, &[10, 20]);
        assert_eq!(
            reports,
            vec![FsRetryReport {
                op: "rename_short",
                outcome: FsRetryOutcome::GaveUp,
                attempts: 3,
                total_wait_ms: 30,
                win32_error: Some(WIN32_ERROR_ACCESS_DENIED),
            }]
        );
        assert_eq!(
            format_fs_retry_report(&reports[0]),
            "event=fs.retry op=rename_short outcome=gave_up attempts=3 total_wait_ms=30 win32_error=5"
        );

        // 5. Sharing error followed by non-sharing error records gave_up with prior retry wait.
        reports.clear();
        let mut mixed: VecDeque<io::Result<()>> = VecDeque::from([
            Err(io::Error::from_raw_os_error(WIN32_ERROR_LOCK_VIOLATION)),
            Err(io::Error::new(io::ErrorKind::NotFound, "vanished")),
        ]);
        let _ = retry_windows_sharing_with_delays(
            "remove_short",
            WINDOWS_SHARING_SHORT_RETRY_DELAYS_MS,
            || mixed.pop_front().unwrap(),
            |_| {},
            |r| {
                counters.record(&r);
                reports.push(r);
            },
        );
        assert_eq!(
            reports,
            vec![FsRetryReport {
                op: "remove_short",
                outcome: FsRetryOutcome::GaveUp,
                attempts: 2,
                total_wait_ms: 10,
                win32_error: Some(WIN32_ERROR_LOCK_VIOLATION),
            }]
        );

        assert_eq!(
            counters.snapshot(),
            FsRetryStats {
                recovered_count: 1,
                gave_up_count: 2,
                total_attempts: 7,
                total_wait_ms: 50,
            }
        );
    }
}
