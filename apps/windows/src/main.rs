#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    inflect_windows::run_app()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("Onset.exe requires Windows.");
    std::process::ExitCode::FAILURE
}
