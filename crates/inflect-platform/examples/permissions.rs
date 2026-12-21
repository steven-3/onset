use inflect_core::{FrontApp, PermissionKind, Permissions, SecretRef, SecretStore};
use inflect_platform::{PlatformFrontApp, PlatformPermissions, PlatformSecretStore};
use std::env;
use std::process::ExitCode;
use std::time::Instant;

fn parse_kind(raw: &str) -> Option<PermissionKind> {
    match raw.to_ascii_lowercase().as_str() {
        "mic" | "microphone" => Some(PermissionKind::Microphone),
        "ax" | "accessibility" => Some(PermissionKind::Accessibility),
        "input" | "input-monitoring" | "input_monitoring" => Some(PermissionKind::InputMonitoring),
        _ => None,
    }
}

fn main() -> ExitCode {
    let perms = PlatformPermissions::new();
    let args: Vec<String> = env::args().skip(1).collect();

    if let Some(flag) = args.first().map(String::as_str) {
        match flag {
            "--request" => {
                let Some(kind) = args.get(1).and_then(|s| parse_kind(s)) else {
                    eprintln!(
                        "usage: permissions --request <microphone|accessibility|input-monitoring>"
                    );
                    return ExitCode::FAILURE;
                };
                match perms.request(kind) {
                    Ok(state) => {
                        println!("{kind}: {state:?}");
                        return ExitCode::SUCCESS;
                    }
                    Err(err) => {
                        eprintln!("request failed: {err}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--open" => {
                let Some(kind) = args.get(1).and_then(|s| parse_kind(s)) else {
                    eprintln!(
                        "usage: permissions --open <microphone|accessibility|input-monitoring>"
                    );
                    return ExitCode::FAILURE;
                };
                match perms.open_settings(kind) {
                    Ok(()) => {
                        println!("opened System Settings for {kind}");
                        return ExitCode::SUCCESS;
                    }
                    Err(err) => {
                        eprintln!("open_settings failed: {err}");
                        return ExitCode::FAILURE;
                    }
                }
            }
            "--check-keychain" => {
                return run_keychain_smoke();
            }
            "--help" | "-h" => {
                println!(
                    "usage: permissions [--request <kind> | --open <kind> | --check-keychain]"
                );
                return ExitCode::SUCCESS;
            }
            _ => {}
        }
    }

    let kinds = [
        PermissionKind::Microphone,
        PermissionKind::Accessibility,
        PermissionKind::InputMonitoring,
    ];

    println!("Onset platform permissions");
    println!("----------------------------");
    for kind in kinds {
        let start = Instant::now();
        let state = perms.check(kind);
        let first_us = start.elapsed().as_micros();

        let bench_start = Instant::now();
        for _ in 0..100 {
            let _ = perms.check(kind);
        }
        let avg_us = bench_start.elapsed().as_micros() as f64 / 100.0;

        #[cfg(target_os = "macos")]
        let settings_url = inflect_platform::macos::permissions::settings_url(kind);
        #[cfg(target_os = "windows")]
        let settings_url = inflect_platform::windows::permissions_logic::settings_url(kind)
            .unwrap_or("(not applicable on Windows)");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let settings_url = "(unsupported)";

        println!(
            "{:<18} {:<14?} first={:>4} us  avg100={:>5.1} us  pane={}",
            kind.to_string(),
            state,
            first_us,
            avg_us,
            settings_url
        );
    }

    #[cfg(target_os = "macos")]
    {
        println!(
            "{:<18} {}",
            "post event access",
            inflect_platform::macos::permissions::can_post_events()
        );
        println!(
            "{:<18} {}",
            "secure input",
            inflect_platform::macos::ax::is_secure_event_input_enabled()
        );
    }

    #[cfg(target_os = "windows")]
    {
        println!("{:<18} {}", "post event access", perms.can_post_events());
        println!(
            "{:<18} {:?}",
            "foreground uipi",
            inflect_platform::windows::inject::check_foreground_uipi()
        );
    }

    let front = PlatformFrontApp::new();
    match front.current() {
        Ok(Some(ctx)) => {
            println!();
            println!(
                "frontmost app: name={:?} bundle_id={:?} window_title={:?} secure={}",
                ctx.app_name, ctx.bundle_id, ctx.window_title, ctx.is_secure_field
            );
        }
        Ok(None) => println!("\nfrontmost app: none"),
        Err(err) => println!("\nfrontmost app error: {err}"),
    }

    #[cfg(target_os = "macos")]
    if let Some(host_app) = responsible_host_app() {
        println!("responsible host app (TCC target): {host_app}");
    }

    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
fn responsible_host_app() -> Option<String> {
    use std::process::Command;

    let mut pid = std::process::id();
    let mut fallback = None;
    for _ in 0..16 {
        if pid <= 1 {
            break;
        }
        let output = Command::new("ps")
            .args(["-o", "ppid=,comm=", "-p", &pid.to_string()])
            .output()
            .ok()?;
        let line = String::from_utf8_lossy(&output.stdout);
        let trimmed = line.trim();
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let ppid: u32 = parts.next()?.trim().parse().ok()?;
        let comm = parts.next()?.trim();
        if let Some(app_end) = comm.find(".app/") {
            return Some(comm[..app_end + 4].to_owned());
        }
        if fallback.is_none() && pid != std::process::id() {
            fallback = Some(comm.to_owned());
        }
        if ppid == pid {
            break;
        }
        pid = ppid;
    }
    fallback
}

fn run_keychain_smoke() -> ExitCode {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let store = PlatformSecretStore::with_service(format!(
        "{}.smoke.{}",
        inflect_core::APP_BUNDLE_ID,
        std::process::id()
    ));
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let store = PlatformSecretStore::new();

    let key = SecretRef::new("smoke-provider-key");
    let value = "sk-inflect-smoke-test-12345";
    let updated = "sk-inflect-smoke-test-updated-67890";

    let run = || -> inflect_core::Result<()> {
        store.delete(&key)?;
        assert_eq!(store.get(&key)?, None, "expected None before set");
        store.set(&key, value)?;
        assert_eq!(store.get(&key)?.as_deref(), Some(value));
        store.set(&key, updated)?;
        assert_eq!(store.get(&key)?.as_deref(), Some(updated));
        #[cfg(target_os = "windows")]
        {
            let oversized =
                "x".repeat(inflect_platform::windows::secrets_logic::MAX_CREDENTIAL_BLOB_BYTES + 1);
            assert!(
                store.set(&key, &oversized).is_err(),
                "expected secret above Windows Credential Manager size limit to be rejected"
            );
            assert_eq!(store.get(&key)?.as_deref(), Some(updated));
        }
        store.delete(&key)?;
        assert_eq!(store.get(&key)?, None, "expected None after delete");
        store.delete(&key)?;
        Ok(())
    };

    match run() {
        Ok(()) => {
            println!(
                "keychain smoke: PASS (get-missing, set, get, update, delete, idempotent-delete)"
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            let _ = store.delete(&key);
            eprintln!("keychain smoke: FAIL ({err})");
            ExitCode::FAILURE
        }
    }
}
