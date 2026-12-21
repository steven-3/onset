#[cfg(target_os = "windows")]
use inflect_core::Modifier;
use inflect_core::{HotkeyBinding, HotkeyEvent, HotkeyListener, InflectError, PermissionKind};
use inflect_platform::{PlatformHotkeyListener, monotonic_now_ns};
use std::env;
use std::process::ExitCode;
#[cfg(any(target_os = "macos", target_os = "windows"))]
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

fn main() -> ExitCode {
    let mut binding = HotkeyBinding::default();
    let mut duration_secs: Option<u64> = None;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--binding" => {
                let Some(raw) = args.next() else {
                    eprintln!("missing value for --binding");
                    return ExitCode::FAILURE;
                };
                match HotkeyBinding::parse(&raw) {
                    Ok(parsed) => binding = parsed,
                    Err(err) => {
                        eprintln!("invalid binding '{raw}': {err}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--seconds" => {
                let Some(raw) = args.next() else {
                    eprintln!("missing value for --seconds");
                    return ExitCode::FAILURE;
                };
                match raw.parse::<u64>() {
                    Ok(secs) => duration_secs = Some(secs),
                    Err(err) => {
                        eprintln!("invalid --seconds '{raw}': {err}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--help" | "-h" => {
                #[cfg(target_os = "windows")]
                println!(
                    "usage: hotkey-watch [--binding \"Right Control\"] [--seconds N]\n\
                     examples:\n\
                     \x20 hotkey-watch\n\
                     \x20 hotkey-watch --binding \"Right Option\"\n\
                     \x20 hotkey-watch --binding \"Control+Option+Space\""
                );
                #[cfg(not(target_os = "windows"))]
                println!(
                    "usage: hotkey-watch [--binding \"Right Option\"] [--seconds N]\n\
                     examples:\n\
                     \x20 hotkey-watch\n\
                     \x20 hotkey-watch --binding \"Fn\"\n\
                     \x20 hotkey-watch --binding \"Control+Option+Space\""
                );
                return ExitCode::SUCCESS;
            }
            other => {
                eprintln!("unknown argument: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    let (tx, rx) = mpsc::channel::<(HotkeyEvent, u64, u64)>();
    let mut listener = PlatformHotkeyListener::new();

    #[cfg(target_os = "macos")]
    let start_result = {
        let tx = tx.clone();
        listener.start_with_timestamps(
            &binding,
            Arc::new(move |event, event_ts_ns| {
                let callback_ts_ns = monotonic_now_ns();
                let _ = tx.send((event, event_ts_ns, callback_ts_ns));
            }),
        )
    };

    #[cfg(target_os = "windows")]
    let start_result = {
        let tx = tx.clone();
        listener.start_with_timestamps(
            &binding,
            Arc::new(move |event, event_ts_ns| {
                let callback_ts_ns = monotonic_now_ns();
                let _ = tx.send((event, event_ts_ns, callback_ts_ns));
            }),
        )
    };

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let start_result = {
        let tx = tx.clone();
        listener.start(
            &binding,
            Box::new(move |event| {
                let callback_ts_ns = monotonic_now_ns();
                let _ = tx.send((event, callback_ts_ns, callback_ts_ns));
            }),
        )
    };

    if let Err(err) = start_result {
        eprintln!("failed to start hotkey listener for '{binding}': {err}");
        if matches!(
            err,
            InflectError::Permission(
                PermissionKind::InputMonitoring | PermissionKind::Accessibility
            )
        ) {
            eprintln!(
                "grant Input Monitoring (or Accessibility) to the app hosting this terminal, then re-run."
            );
            eprintln!(
                "run `cargo run -p inflect-platform --example permissions` to inspect TCC status."
            );
        }
        return ExitCode::FAILURE;
    }

    #[cfg(target_os = "macos")]
    let tap_mode = match listener.is_listen_only() {
        Some(true) => "listen-only",
        Some(false) => "active-filter",
        None => "unknown",
    };
    #[cfg(target_os = "windows")]
    let tap_mode = match listener.is_listen_only() {
        Some(true) => "listen-only",
        Some(false) => "WH_KEYBOARD_LL",
        None => "unknown",
    };
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let tap_mode = "platform";

    #[cfg(target_os = "windows")]
    {
        let has_altgr = PlatformHotkeyListener::active_layout_has_altgr();
        if has_altgr
            && binding
                .modifiers
                .iter()
                .any(|m| matches!(m, Modifier::Option | Modifier::RightOption))
        {
            eprintln!(
                "warning: active keyboard layout uses AltGr on Right Alt; Right Control is recommended."
            );
        }
    }

    println!(
        "watching hotkey '{binding}' ({}) via {tap_mode} tap. Press Ctrl-C to stop.",
        binding.display_symbols()
    );
    if let Some(secs) = duration_secs {
        println!("auto-stopping after {secs}s...");
    }

    let deadline = duration_secs.map(|s| std::time::Instant::now() + Duration::from_secs(s));
    let mut count = 0_u64;

    loop {
        let recv_result = match deadline {
            Some(end) => {
                let Some(rem) = end.checked_duration_since(std::time::Instant::now()) else {
                    break;
                };
                match rx.recv_timeout(rem) {
                    Ok(item) => Ok(item),
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
            None => rx.recv().map_err(|_| ()),
        };

        let Ok((event, event_ts_ns, callback_ts_ns)) = recv_result else {
            break;
        };

        count += 1;
        print_event(count, event, event_ts_ns, callback_ts_ns);
    }

    #[cfg(target_os = "windows")]
    {
        let health = listener.windows_health();
        println!("windows health before stop: {health:?}");
    }

    let _ = listener.stop();
    // Drain any release emitted synchronously during `stop()` so it is visible in output.
    while let Ok((event, event_ts_ns, callback_ts_ns)) = rx.try_recv() {
        count += 1;
        print_event(count, event, event_ts_ns, callback_ts_ns);
    }
    println!("stopped after {count} event(s).");
    ExitCode::SUCCESS
}

fn print_event(count: u64, event: HotkeyEvent, event_ts_ns: u64, callback_ts_ns: u64) {
    let delay_ns = callback_ts_ns.saturating_sub(event_ts_ns);
    let delay_ms = delay_ns as f64 / 1_000_000.0;
    println!(
        "#{count:<4} {:<10?} event_at_ms={} delay={:.3} ms ({} us)",
        event.kind,
        event.at_ms,
        delay_ms,
        delay_ns / 1_000
    );
}
