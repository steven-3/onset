//! Onset with its models from a server on this machine, for the Wine check of a fresh PC
//! (`scripts/wine/run-checks-in-vm.py`, step 6e). It is the whole app: only the address of the
//! models differs, and `ONSET_TEST_OLD_PROCESSOR=1` makes it see a processor without AVX2. Sizes
//! and hashes are checked as in the shipped app, which has neither switch.
//!
//! `ONSET_TEST_MODELS` is the server, such as `http://127.0.0.1:8099`.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let mut sources = inflect_windows::Sources::shipped();
    let origin = std::env::var("ONSET_TEST_MODELS").expect("ONSET_TEST_MODELS");
    assert!(origin.starts_with("http://127.0.0.1:"), "a local server");
    sources.downloader = sources.downloader.with_test_origin(origin);
    if std::env::var_os("ONSET_TEST_OLD_PROCESSOR").is_some() {
        sources.processor.avx2 = false;
    }
    inflect_windows::run_app_with(sources)
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("first-run-check.exe requires Windows.");
    std::process::ExitCode::FAILURE
}
