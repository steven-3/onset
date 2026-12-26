use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

const WIN32_ERROR_ACCESS_DENIED: i32 = 5;
const WIN32_ERROR_SHARING_VIOLATION: i32 = 32;
const WIN32_ERROR_LOCK_VIOLATION: i32 = 33;

/// The waits after a Windows sharing error: 9 between 10 attempts, 510 ms in all.
const SHARING_RETRY_DELAYS_MS: [u64; 9] = [10, 20, 30, 40, 50, 60, 75, 100, 125];

/// Whether `err` is a Windows sharing, lock, or delete-pending error, which soon passes.
fn is_sharing_error(err: &io::Error) -> bool {
    match err.raw_os_error() {
        Some(code) => matches!(
            code,
            WIN32_ERROR_ACCESS_DENIED | WIN32_ERROR_SHARING_VIOLATION | WIN32_ERROR_LOCK_VIOLATION
        ),
        None => err.kind() == io::ErrorKind::PermissionDenied,
    }
}

/// Runs `op`, and again after a wait for as long as it meets a sharing error and waits are left.
fn retry_sharing<T>(
    mut op: impl FnMut() -> io::Result<T>,
    mut sleep: impl FnMut(Duration),
) -> io::Result<T> {
    for delay_ms in SHARING_RETRY_DELAYS_MS {
        match op() {
            Err(err) if is_sharing_error(&err) => sleep(Duration::from_millis(delay_ms)),
            done => return done,
        }
    }
    op()
}

/// Runs `op`. On Windows a virus scanner, or a reader without `FILE_SHARE_DELETE`, can hold the
/// file for a moment, so there it tries for up to 510 ms.
fn past_other_readers<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    if cfg!(windows) {
        retry_sharing(op, std::thread::sleep)
    } else {
        op()
    }
}

/// Renames `from` over `to`, also when something holds `to` for a moment.
pub fn rename_replacing(from: &Path, to: &Path) -> io::Result<()> {
    past_other_readers(|| fs::rename(from, to))
}

/// Removes `path`, also when something holds it for a moment.
pub fn remove_file_retrying(path: &Path) -> io::Result<()> {
    past_other_readers(|| fs::remove_file(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `op` returns in turn, and how long was waited.
    fn retried(outcomes: impl IntoIterator<Item = io::Result<()>>) -> (io::Result<()>, Vec<u64>) {
        let mut outcomes = outcomes.into_iter();
        let mut slept = Vec::new();
        let done = retry_sharing(
            || outcomes.next().expect("no further attempt"),
            |delay| slept.push(delay.as_millis() as u64),
        );
        assert!(outcomes.next().is_none(), "an attempt is missing");
        (done, slept)
    }

    fn windows(code: i32) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(code))
    }

    #[test]
    fn a_file_that_something_holds_for_a_moment_is_tried_again() {
        let denied = Err(io::Error::new(io::ErrorKind::PermissionDenied, "denied"));
        let (done, slept) = retried([windows(5), windows(32), windows(33), denied, Ok(())]);
        assert!(done.is_ok());
        assert_eq!(slept, [10, 20, 30, 40]);
    }

    #[test]
    fn a_file_that_something_keeps_gives_up_after_half_a_second() {
        let (done, slept) = retried((0..10).map(|_| windows(32)));
        assert_eq!(done.unwrap_err().raw_os_error(), Some(32));
        assert_eq!(slept.iter().sum::<u64>(), 510);
    }

    #[test]
    fn any_other_error_ends_it_at_once() {
        for code in [2, 3, 17, 80, 87, 112, 145, 183] {
            let (done, slept) = retried([windows(code)]);
            assert_eq!(done.unwrap_err().raw_os_error(), Some(code));
            assert!(slept.is_empty());
        }
        let missing = Err(io::Error::new(io::ErrorKind::NotFound, "vanished"));
        let (done, slept) = retried([windows(33), missing]);
        assert_eq!(done.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(slept, [10]);
    }
}
