//! How the model helpers end.

/// Ends this process at once with `code`, whatever its other threads are doing. What was written
/// has to be flushed before.
///
/// An ordinary exit runs the exit handlers of the C++ libraries first. ggml takes its GPU device
/// down there, and aborts, with a crash report, when a model is still on it: one a thread is still
/// loading or listening with, or one that was not dropped. The system takes everything back anyway.
pub fn end_process(code: i32) -> ! {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn _exit(code: i32) -> !;
        }
        // SAFETY: `_exit` takes any code and does not return.
        unsafe { _exit(code) }
    }
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn TerminateProcess(process: *mut std::ffi::c_void, code: u32) -> i32;
        }
        // SAFETY: the pseudo-handle of this process is always valid and needs no closing.
        unsafe { TerminateProcess(GetCurrentProcess(), code.cast_unsigned()) };
        // Only reached when Windows refuses, which it has no reason for.
        std::process::abort()
    }
    #[cfg(not(any(unix, windows)))]
    std::process::exit(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    const CHILD: &str = "ONSET_TEST_ENDS_AT_ONCE";

    unsafe extern "C" {
        fn atexit(handler: extern "C" fn()) -> i32;
    }

    extern "C" fn abort() {
        std::process::abort();
    }

    /// This test starts itself again as a process with an exit handler that aborts, as ggml's does.
    #[test]
    fn a_process_ends_with_its_code_and_runs_no_exit_handler() {
        if std::env::var_os(CHILD).is_some() {
            // SAFETY: the handler is a plain function that lives as long as the process.
            assert_eq!(unsafe { atexit(abort) }, 0);
            end_process(7);
        }
        let ended = Command::new(std::env::current_exe().unwrap())
            .args(["a_process_ends_with_its_code", "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        assert_eq!(ended.status.code(), Some(7), "{:?}", ended.status);
    }
}
