use inflect_core::{InflectError, ModelKind, PermissionKind, PermissionState, Result};
use inflect_engine::{Engine, rotated_log_path};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Ok,
    Warn,
    Fail,
    NotImplemented,
}

impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
            Self::NotImplemented => "NOT_IMPLEMENTED",
        }
    }
}

struct CheckLine {
    name: &'static str,
    verdict: Verdict,
    detail: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
struct AppLogSummary {
    log_exists: bool,
    latest_readiness: Option<String>,
    latest_dictation: Option<String>,
}

pub fn run_doctor(engine: &Engine, json: bool) -> Result<()> {
    if json {
        println!("{}", engine.diagnostics_json()?);
        return Ok(());
    }

    let mut checks = Vec::new();
    let paths = engine.paths();

    let root_ok = dir_is_accessible(paths.root());
    let local_root_ok = dir_is_accessible(paths.local_root());
    let models_dir = paths.models_dir();
    let models_ok = dir_is_accessible(&models_dir);
    checks.push(CheckLine {
        name: "data_paths",
        verdict: if root_ok && local_root_ok && models_ok {
            Verdict::Ok
        } else {
            Verdict::Warn
        },
        detail: format_data_paths_detail(paths),
    });

    for (name, kind, required) in [
        ("permission.microphone", PermissionKind::Microphone, true),
        (
            "permission.accessibility",
            PermissionKind::Accessibility,
            false,
        ),
        (
            "permission.input_monitoring",
            PermissionKind::InputMonitoring,
            false,
        ),
    ] {
        let state = engine.check_permission(kind);
        let (verdict, detail) =
            format_permission_check(kind, state, required, cfg!(target_os = "windows"));
        checks.push(CheckLine {
            name,
            verdict,
            detail,
        });
    }

    #[cfg(target_os = "windows")]
    append_windows_checks(&mut checks, paths);

    match engine.list_microphones() {
        Ok(devices) if !devices.is_empty() => {
            let default_name = devices
                .iter()
                .find(|d| d.is_default)
                .map(|d| d.name.as_str())
                .unwrap_or("none");
            checks.push(CheckLine {
                name: "devices",
                verdict: Verdict::Ok,
                detail: format!("{} input device(s), default: {default_name}", devices.len()),
            });
        }
        Ok(_) => checks.push(CheckLine {
            name: "devices",
            verdict: Verdict::Warn,
            detail: "no microphone input devices found".to_owned(),
        }),
        Err(InflectError::NotImplemented(detail)) => checks.push(CheckLine {
            name: "devices",
            verdict: Verdict::NotImplemented,
            detail,
        }),
        Err(err) => checks.push(CheckLine {
            name: "devices",
            verdict: Verdict::Fail,
            detail: err.to_string(),
        }),
    }

    let settings = engine.settings();
    let installed_check = engine.installed_models();
    match (&settings.speech_model, installed_check) {
        (_, Err(InflectError::NotImplemented(detail))) => checks.push(CheckLine {
            name: "model",
            verdict: Verdict::NotImplemented,
            detail: format!(
                "configured={} ({detail})",
                settings
                    .speech_model
                    .as_ref()
                    .map_or("none", |m| m.as_str())
            ),
        }),
        (Some(active), Ok(installed)) => {
            let speech_installed = installed
                .iter()
                .filter(|m| m.spec.kind == ModelKind::Speech)
                .count();
            let llm_installed = installed
                .iter()
                .filter(|m| m.spec.kind == ModelKind::Llm)
                .count();
            if let Some(found) = installed.iter().find(|m| &m.spec.id == active) {
                checks.push(CheckLine {
                    name: "model",
                    verdict: Verdict::Ok,
                    detail: format!(
                        "active={} at {} ({} speech, {} llm installed)",
                        active,
                        found.path.display(),
                        speech_installed,
                        llm_installed
                    ),
                });
            } else {
                checks.push(CheckLine {
                    name: "model",
                    verdict: Verdict::Fail,
                    detail: format!(
                        "configured model '{active}' is not installed ({speech_installed} speech, {llm_installed} llm installed)"
                    ),
                });
            }
        }
        (None, Ok(installed)) => {
            let speech_installed = installed
                .iter()
                .filter(|m| m.spec.kind == ModelKind::Speech)
                .count();
            let llm_installed = installed
                .iter()
                .filter(|m| m.spec.kind == ModelKind::Llm)
                .count();
            if let Some(rec) = installed
                .iter()
                .find(|m| m.spec.kind == ModelKind::Speech && m.spec.recommended)
            {
                checks.push(CheckLine {
                    name: "model",
                    verdict: Verdict::Ok,
                    detail: format!(
                        "default={} (recommended) at {} ({} speech, {} llm installed)",
                        rec.spec.id,
                        rec.path.display(),
                        speech_installed,
                        llm_installed
                    ),
                });
            } else {
                checks.push(CheckLine {
                    name: "model",
                    verdict: Verdict::Warn,
                    detail: format!(
                        "no active speech model selected ({speech_installed} speech, {llm_installed} llm installed)"
                    ),
                });
            }
        }
        (_, Err(err)) => checks.push(CheckLine {
            name: "model",
            verdict: Verdict::Fail,
            detail: err.to_string(),
        }),
    }

    let vocab_count = engine.list_vocab().map(|v| v.len()).unwrap_or(0);
    let history_count = engine.history().map(|h| h.len()).unwrap_or(0);
    checks.push(CheckLine {
        name: "stores",
        verdict: Verdict::Ok,
        detail: format!(
            "modes={} providers={} vocab={} history={} active_mode={} hotkey={}",
            settings.modes.len(),
            settings.providers.len(),
            vocab_count,
            history_count,
            settings.mode,
            settings.hotkey
        ),
    });

    checks.push(CheckLine {
        name: "engine_status",
        verdict: Verdict::Ok,
        detail: format!("{:?}", engine.status()),
    });

    let log_path = paths.log_path();
    let app_log = read_app_log_summary(&log_path);
    checks.push(match app_log.latest_readiness {
        Some(line) => CheckLine {
            name: "app_log.readiness",
            verdict: Verdict::Ok,
            detail: format!("from app log ({}): {line}", log_path.display()),
        },
        None if app_log.log_exists => CheckLine {
            name: "app_log.readiness",
            verdict: Verdict::Warn,
            detail: format!(
                "from app log ({}): no readiness line recorded yet",
                log_path.display()
            ),
        },
        None => CheckLine {
            name: "app_log.readiness",
            verdict: Verdict::Warn,
            detail: format!(
                "from app log ({}): not found (written only by the Onset app)",
                log_path.display()
            ),
        },
    });

    checks.push(match app_log.latest_dictation {
        Some(line) => CheckLine {
            name: "app_log.dictation",
            verdict: Verdict::Ok,
            detail: format!("from app log ({}): {line}", log_path.display()),
        },
        None if app_log.log_exists => CheckLine {
            name: "app_log.dictation",
            verdict: Verdict::Warn,
            detail: format!(
                "from app log ({}): no dictation line recorded yet",
                log_path.display()
            ),
        },
        None => CheckLine {
            name: "app_log.dictation",
            verdict: Verdict::Warn,
            detail: format!(
                "from app log ({}): not found (written only by the Onset app)",
                log_path.display()
            ),
        },
    });

    for check in checks {
        println!(
            "[{:15}] {:28} {}",
            check.verdict.label(),
            check.name,
            check.detail
        );
    }

    Ok(())
}

fn read_app_log_summary(log_path: &Path) -> AppLogSummary {
    let mut summary = AppLogSummary::default();
    let candidates = [log_path.to_path_buf(), rotated_log_path(log_path)];

    for candidate in &candidates {
        let Ok(contents) = fs::read_to_string(candidate) else {
            continue;
        };
        summary.log_exists = true;
        for line in contents.lines().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if summary.latest_readiness.is_none() && trimmed.contains(" event=readiness ") {
                summary.latest_readiness = Some(trimmed.to_owned());
            }
            if summary.latest_dictation.is_none() && trimmed.contains(" event=dictation.") {
                summary.latest_dictation = Some(trimmed.to_owned());
            }
            if summary.latest_readiness.is_some() && summary.latest_dictation.is_some() {
                return summary;
            }
        }
    }

    summary
}

fn format_permission_check(
    kind: PermissionKind,
    state: PermissionState,
    required: bool,
    is_windows: bool,
) -> (Verdict, String) {
    if is_windows {
        return match kind {
            PermissionKind::Microphone => match state {
                PermissionState::Granted => (Verdict::Ok, "granted".to_owned()),
                PermissionState::NotDetermined => (
                    Verdict::Warn,
                    "not determined (check Windows Settings > Privacy & security > Microphone > \"Let desktop apps access your microphone\")".to_owned(),
                ),
                PermissionState::Denied => (
                    Verdict::Fail,
                    "denied (enable in Windows Settings > Privacy & security > Microphone > \"Let desktop apps access your microphone\")".to_owned(),
                ),
            },
            PermissionKind::Accessibility | PermissionKind::InputMonitoring => {
                (Verdict::Ok, "not applicable on Windows".to_owned())
            }
        };
    }

    match state {
        PermissionState::Granted => (Verdict::Ok, "granted".to_owned()),
        PermissionState::NotDetermined => (
            Verdict::Warn,
            "not determined (request in app or macOS Privacy settings)".to_owned(),
        ),
        PermissionState::Denied => (
            if required {
                Verdict::Fail
            } else {
                Verdict::Warn
            },
            "denied".to_owned(),
        ),
    }
}

#[cfg(any(test, target_os = "windows"))]
const LOW_FREE_SPACE_WARN_BYTES: u64 = 2 * 1024 * 1024 * 1024;

#[cfg(any(test, target_os = "windows"))]
fn format_windows_elevation_check(elevated: Option<bool>) -> CheckLine {
    match elevated {
        Some(true) => CheckLine {
            name: "windows.elevation",
            verdict: Verdict::Ok,
            detail: "elevated (can paste into elevated and standard windows)".to_owned(),
        },
        Some(false) => CheckLine {
            name: "windows.elevation",
            verdict: Verdict::Ok,
            detail: "standard user (UIPI blocks pasting into elevated windows; clipboard fallback is used)".to_owned(),
        },
        None => CheckLine {
            name: "windows.elevation",
            verdict: Verdict::Warn,
            detail: "unknown (could not query process token elevation)".to_owned(),
        },
    }
}

#[cfg(any(test, target_os = "windows"))]
fn normalize_windows_path_for_compare(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    stripped
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

#[cfg(any(test, target_os = "windows"))]
fn path_is_within_windows_dir(candidate: &Path, dir: &Path) -> bool {
    let cand = normalize_windows_path_for_compare(&candidate.to_string_lossy());
    let base = normalize_windows_path_for_compare(&dir.to_string_lossy());
    if base.is_empty() || cand.len() < base.len() {
        return false;
    }
    if cand == base {
        return true;
    }
    cand.starts_with(&base) && cand.as_bytes().get(base.len()) == Some(&b'\\')
}

#[cfg(any(test, target_os = "windows"))]
fn models_dir_in_roaming(
    models_dir: &Path,
    roaming_root: &Path,
    local_root: &Path,
    appdata_env: Option<&Path>,
) -> bool {
    if roaming_root != local_root && path_is_within_windows_dir(models_dir, roaming_root) {
        return true;
    }
    appdata_env.is_some_and(|appdata| path_is_within_windows_dir(models_dir, appdata))
}

#[cfg(any(test, target_os = "windows"))]
fn format_windows_storage_check(
    models_dir: &Path,
    in_roaming: bool,
    free_bytes: Option<u64>,
) -> CheckLine {
    let free_text = match free_bytes {
        Some(bytes) => format!("{:.1} GB free", bytes as f64 / (1024.0 * 1024.0 * 1024.0)),
        None => "free space unknown".to_owned(),
    };
    let low_space = free_bytes.is_some_and(|b| b < LOW_FREE_SPACE_WARN_BYTES);
    let (verdict, location) = if in_roaming {
        (
            Verdict::Warn,
            format!(
                "models_dir={} sits in roaming AppData; move to local AppData or set INFLECT_MODELS_DIR",
                models_dir.display()
            ),
        )
    } else if low_space {
        (
            Verdict::Warn,
            format!("models_dir={} (low disk space)", models_dir.display()),
        )
    } else if free_bytes.is_none() {
        (
            Verdict::Warn,
            format!(
                "models_dir={} (could not measure volume free space)",
                models_dir.display()
            ),
        )
    } else {
        (Verdict::Ok, format!("models_dir={}", models_dir.display()))
    };
    CheckLine {
        name: "windows.storage",
        verdict,
        detail: format!("{location}; {free_text}"),
    }
}

#[cfg(any(test, target_os = "windows"))]
fn format_windows_gpu_check(vulkan_loaded: bool, adapters: &[String]) -> CheckLine {
    let adapter_text = if adapters.is_empty() {
        "none detected".to_owned()
    } else {
        adapters.join(", ")
    };
    if vulkan_loaded {
        CheckLine {
            name: "windows.gpu",
            verdict: Verdict::Ok,
            detail: format!("vulkan-1.dll=present adapters=[{adapter_text}]"),
        }
    } else {
        CheckLine {
            name: "windows.gpu",
            verdict: Verdict::Warn,
            detail: format!("vulkan-1.dll=missing adapters=[{adapter_text}]"),
        }
    }
}

#[cfg(any(test, target_os = "windows"))]
fn format_windows_vc_runtime_check(dll_results: &[(&str, bool)]) -> CheckLine {
    let missing: Vec<&str> = dll_results
        .iter()
        .filter_map(|&(name, present)| (!present).then_some(name))
        .collect();
    if missing.is_empty() {
        let names: Vec<&str> = dll_results.iter().map(|&(name, _)| name).collect();
        CheckLine {
            name: "windows.vc_runtime",
            verdict: Verdict::Ok,
            detail: format!("present ({})", names.join(", ")),
        }
    } else {
        CheckLine {
            name: "windows.vc_runtime",
            verdict: Verdict::Warn,
            detail: format!(
                "missing {} (required by dynamically linked helpers)",
                missing.join(", ")
            ),
        }
    }
}

#[cfg(any(test, target_os = "windows"))]
fn nearest_existing_ancestor(path: &Path) -> Option<std::path::PathBuf> {
    let mut cursor = Some(path);
    while let Some(dir) = cursor {
        if dir.exists() {
            return Some(dir.to_path_buf());
        }
        cursor = dir.parent().filter(|p| !p.as_os_str().is_empty());
    }
    None
}

#[cfg(target_os = "windows")]
fn append_windows_checks(checks: &mut Vec<CheckLine>, paths: &inflect_core::DataPaths) {
    let models_dir = paths.models_dir();
    let appdata_env = std::env::var_os("APPDATA")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from);
    let in_roaming = models_dir_in_roaming(
        &models_dir,
        paths.root(),
        paths.local_root(),
        appdata_env.as_deref(),
    );
    let free_bytes = nearest_existing_ancestor(&models_dir)
        .and_then(|existing| windows_available_disk_space(&existing));

    checks.push(format_windows_elevation_check(windows_is_elevated()));
    checks.push(format_windows_storage_check(
        &models_dir,
        in_roaming,
        free_bytes,
    ));

    let vulkan_present = windows_dll_loadable(
        "vulkan-1.dll",
        windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32,
    );
    let adapters = crate::metrics::windows_gpu_adapters();
    checks.push(format_windows_gpu_check(vulkan_present, &adapters));

    let vc_flags = windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_APPLICATION_DIR
        | windows_sys::Win32::System::LibraryLoader::LOAD_LIBRARY_SEARCH_SYSTEM32;
    let vc_results = [
        (
            "vcruntime140.dll",
            windows_dll_loadable("vcruntime140.dll", vc_flags),
        ),
        (
            "vcruntime140_1.dll",
            windows_dll_loadable("vcruntime140_1.dll", vc_flags),
        ),
        (
            "msvcp140.dll",
            windows_dll_loadable("msvcp140.dll", vc_flags),
        ),
    ];
    checks.push(format_windows_vc_runtime_check(&vc_results));
}

#[cfg(target_os = "windows")]
fn windows_is_elevated() -> Option<bool> {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    unsafe {
        CloseHandle(token);
    }
    (ok != 0).then_some(elevation.TokenIsElevated != 0)
}

#[cfg(any(test, target_os = "windows"))]
fn is_windows_unc_wide(units: &[u16]) -> bool {
    const SLASH: u16 = b'/' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    let is_sep = |u: u16| u == BACKSLASH || u == SLASH;

    if units.len() < 3 || !is_sep(units[0]) || !is_sep(units[1]) {
        return false;
    }
    if matches!(units[2], 0x003F | 0x002E) && units.get(3).copied().is_some_and(is_sep) {
        let rest = &units[4..];
        return rest.len() > 4
            && rest[0] <= 0x7f
            && (rest[0] as u8).eq_ignore_ascii_case(&b'u')
            && rest[1] <= 0x7f
            && (rest[1] as u8).eq_ignore_ascii_case(&b'n')
            && rest[2] <= 0x7f
            && (rest[2] as u8).eq_ignore_ascii_case(&b'c')
            && is_sep(rest[3]);
    }
    !is_sep(units[2])
}

#[cfg(any(test, target_os = "windows"))]
fn disk_space_query_wide(units: &[u16]) -> Vec<u16> {
    const SLASH: u16 = b'/' as u16;
    const BACKSLASH: u16 = b'\\' as u16;

    let mut out = units.to_vec();
    if is_windows_unc_wide(&out) {
        if out.last().copied() == Some(SLASH) {
            if let Some(last) = out.last_mut() {
                *last = BACKSLASH;
            }
        } else if out.last().copied() != Some(BACKSLASH) {
            out.push(BACKSLASH);
        }
    }
    out.push(0);
    out
}

#[cfg(target_os = "windows")]
fn windows_available_disk_space(path: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    let wide = disk_space_query_wide(&units);
    let mut available: u64 = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(available)
}

#[cfg(target_os = "windows")]
fn windows_dll_loadable(name: &str, flags: u32) -> bool {
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryExW;

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), flags) };
    if module.is_null() {
        return false;
    }
    unsafe {
        FreeLibrary(module);
    }
    true
}

fn format_data_paths_detail(paths: &inflect_core::DataPaths) -> String {
    let models_dir = paths.models_dir();
    if paths.local_root() == paths.root() {
        format!(
            "home={} models_dir={} settings={}",
            paths.root().display(),
            models_dir.display(),
            paths.settings_path().display()
        )
    } else {
        format!(
            "home={} local={} models_dir={} settings={}",
            paths.root().display(),
            paths.local_root().display(),
            models_dir.display(),
            paths.settings_path().display()
        )
    }
}

fn dir_is_accessible(dir: &Path) -> bool {
    if dir.exists() {
        fs::metadata(dir).map(|m| m.is_dir()).unwrap_or(false)
    } else if let Some(parent) = dir.parent() {
        dir_is_accessible(parent)
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_root(label: &str) -> std::path::PathBuf {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "inflect-doctor-test-{label}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Failure modes covered:
    // 1. Missing log file creates the logs directory or file instead of remaining read-only.
    // 2. Multiple readiness or dictation lines return the earliest instead of the latest line.
    // 3. Log rotation hides the latest readiness line in `.1` when active log only has recent dictation lines.

    #[test]
    fn missing_app_log_stays_missing_and_returns_empty_summary() {
        let root = temp_root("missing");
        let log_path = root.join("logs").join("inflect.log");

        let summary = read_app_log_summary(&log_path);
        assert_eq!(summary, AppLogSummary::default());
        assert!(!log_path.exists());
        assert!(!log_path.parent().unwrap().exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_latest_readiness_and_dictation_across_active_and_rotated_logs() {
        let root = temp_root("rotated");
        let logs_dir = root.join("logs");
        fs::create_dir_all(&logs_dir).unwrap();
        let active = logs_dir.join("inflect.log");
        let backup = rotated_log_path(&active);

        fs::write(
            &backup,
            concat!(
                "2026-12-19T10:00:00.000Z event=readiness trigger=launch microphone=granted\n",
                "2026-12-19T10:00:01.000Z event=readiness trigger=changed microphone=granted accessibility_trusted=true\n",
                "2026-12-19T10:00:05.000Z event=dictation.delivered session=1 outcome=completed\n",
            ),
        )
        .unwrap();
        fs::write(
            &active,
            concat!(
                "2026-12-19T10:01:00.000Z event=dictation.started session=2 trigger=hold\n",
                "2026-12-19T10:01:02.000Z event=dictation.delivered session=2 outcome=completed delivery=pasted\n",
            ),
        )
        .unwrap();

        let summary = read_app_log_summary(&active);
        assert!(summary.log_exists);
        assert_eq!(
            summary.latest_readiness.as_deref(),
            Some(
                "2026-12-19T10:00:01.000Z event=readiness trigger=changed microphone=granted accessibility_trusted=true"
            )
        );
        assert_eq!(
            summary.latest_dictation.as_deref(),
            Some(
                "2026-12-19T10:01:02.000Z event=dictation.delivered session=2 outcome=completed delivery=pasted"
            )
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn format_data_paths_detail_omits_local_when_same_and_shows_both_when_split() {
        let unified_root = std::path::PathBuf::from("/tmp/onset-home");
        let unified = inflect_core::DataPaths::from_root(&unified_root);
        assert_eq!(
            format_data_paths_detail(&unified),
            format!(
                "home={} models_dir={} settings={}",
                unified_root.display(),
                unified_root.join("models").display(),
                unified_root.join("settings.json").display()
            )
        );

        let roaming = std::path::PathBuf::from("/tmp/roaming/Onset");
        let local = std::path::PathBuf::from("/tmp/local/Onset");
        let split = inflect_core::DataPaths::from_roots(&roaming, &local);
        assert_eq!(
            format_data_paths_detail(&split),
            format!(
                "home={} local={} models_dir={} settings={}",
                roaming.display(),
                local.display(),
                local.join("models").display(),
                roaming.join("settings.json").display()
            )
        );
    }

    // Failure modes covered:
    // 1. Windows doctor points users to macOS Privacy settings or flags Accessibility/InputMonitoring.
    // 2. Roaming AppData check misses mixed-case / verbatim paths or false-matches sibling dirs.
    // 3. Windows elevation, storage (roaming or low free space), GPU, and VC runtime rows pick wrong verdicts.
    // 4. nearest_existing_ancestor fails on nested nonexistent dirs or creates directories.
    #[test]
    fn windows_doctor_checks_report_windows_concepts_and_roaming_warnings() {
        let (v_mic_denied, d_mic_denied) = format_permission_check(
            PermissionKind::Microphone,
            PermissionState::Denied,
            true,
            true,
        );
        assert_eq!(v_mic_denied, Verdict::Fail);
        assert!(d_mic_denied.contains("Windows Settings"));
        assert!(!d_mic_denied.contains("macOS"));

        let (v_mic_nd, d_mic_nd) = format_permission_check(
            PermissionKind::Microphone,
            PermissionState::NotDetermined,
            true,
            true,
        );
        assert_eq!(v_mic_nd, Verdict::Warn);
        assert!(d_mic_nd.contains("Let desktop apps access your microphone"));

        let (v_ax, d_ax) = format_permission_check(
            PermissionKind::Accessibility,
            PermissionState::Denied,
            false,
            true,
        );
        assert_eq!(v_ax, Verdict::Ok);
        assert_eq!(d_ax, "not applicable on Windows");

        let (v_im, d_im) = format_permission_check(
            PermissionKind::InputMonitoring,
            PermissionState::NotDetermined,
            false,
            true,
        );
        assert_eq!(v_im, Verdict::Ok);
        assert_eq!(d_im, "not applicable on Windows");

        // macOS wording stays unchanged.
        let (v_mac, d_mac) = format_permission_check(
            PermissionKind::Microphone,
            PermissionState::NotDetermined,
            true,
            false,
        );
        assert_eq!(v_mac, Verdict::Warn);
        assert!(d_mac.contains("macOS Privacy settings"));

        // Roaming detection across casing, verbatim prefix, and sibling-prefix boundary.
        let roaming = Path::new(r"C:\Users\Alice\AppData\Roaming\Onset");
        let local = Path::new(r"C:\Users\Alice\AppData\Local\Onset");
        let appdata = Path::new(r"C:\Users\Alice\AppData\Roaming");
        assert!(models_dir_in_roaming(
            Path::new(r"\\?\c:\users\alice\appdata\roaming\onset\models"),
            roaming,
            local,
            Some(appdata),
        ));
        assert!(models_dir_in_roaming(
            Path::new(r"C:\Users\Alice\AppData\Roaming\custom-models"),
            local,
            local,
            Some(appdata),
        ));
        assert!(!models_dir_in_roaming(
            Path::new(r"C:\Users\Alice\AppData\Local\Onset\models"),
            roaming,
            local,
            Some(appdata),
        ));
        assert!(!models_dir_in_roaming(
            Path::new(r"C:\Users\Alice\AppData\Roaming2\models"),
            roaming,
            local,
            Some(appdata),
        ));

        let elevated = format_windows_elevation_check(Some(true));
        assert_eq!(elevated.verdict, Verdict::Ok);
        let standard = format_windows_elevation_check(Some(false));
        assert_eq!(standard.verdict, Verdict::Ok);
        assert!(standard.detail.contains("UIPI"));
        let unknown_elev = format_windows_elevation_check(None);
        assert_eq!(unknown_elev.verdict, Verdict::Warn);

        let roaming_storage = format_windows_storage_check(
            Path::new(r"C:\Users\Alice\AppData\Roaming\Onset\models"),
            true,
            Some(50 * 1024 * 1024 * 1024),
        );
        assert_eq!(roaming_storage.verdict, Verdict::Warn);
        assert!(roaming_storage.detail.contains("roaming AppData"));

        let low_storage = format_windows_storage_check(
            Path::new(r"C:\Users\Alice\AppData\Local\Onset\models"),
            false,
            Some(512 * 1024 * 1024),
        );
        assert_eq!(low_storage.verdict, Verdict::Warn);
        assert!(low_storage.detail.contains("low disk space"));

        let healthy_storage = format_windows_storage_check(
            Path::new(r"C:\Users\Alice\AppData\Local\Onset\models"),
            false,
            Some(20 * 1024 * 1024 * 1024),
        );
        assert_eq!(healthy_storage.verdict, Verdict::Ok);
        assert!(healthy_storage.detail.contains("20.0 GB free"));

        let gpu_ok = format_windows_gpu_check(true, &["NVIDIA GeForce RTX 4070".to_owned()]);
        assert_eq!(gpu_ok.verdict, Verdict::Ok);
        assert!(gpu_ok.detail.contains("vulkan-1.dll=present"));

        let gpu_missing = format_windows_gpu_check(false, &[]);
        assert_eq!(gpu_missing.verdict, Verdict::Warn);
        assert!(gpu_missing.detail.contains("vulkan-1.dll=missing"));
        assert!(
            !gpu_missing.detail.contains("CPU"),
            "GPU row must not claim helpers fall back to CPU: {}",
            gpu_missing.detail
        );

        let unmeasured_storage =
            format_windows_storage_check(Path::new(r"Z:\missing\models"), false, None);
        assert_eq!(unmeasured_storage.verdict, Verdict::Warn);
        assert!(unmeasured_storage.detail.contains("free space unknown"));

        let encode = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let decode_nul = |w: &[u16]| -> String {
            assert_eq!(w.last(), Some(&0), "must be NUL-terminated");
            String::from_utf16(&w[..w.len() - 1]).expect("valid utf16")
        };

        // Failure modes covered for UNC disk-space queries:
        // 1. Bare UNC share or subfolder omits the trailing backslash required by GetDiskFreeSpaceExW.
        // 2. UNC path already ending in `\` gets a duplicate backslash, or trailing `/` is not normalized.
        // 3. Verbatim `\\?\UNC\...` path omits trailing backslash while `\\?\C:\...` or `C:\...` is wrongly modified.
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\server\models"))),
            r"\\server\models\"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\server\share\models"))),
            r"\\server\share\models\"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\server\models\"))),
            r"\\server\models\"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode("//server/models/"))),
            r"//server/models\"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\?\UNC\server\models"))),
            r"\\?\UNC\server\models\"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\?\C:\Users\Alice"))),
            r"\\?\C:\Users\Alice"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"C:\Users\Alice\models"))),
            r"C:\Users\Alice\models"
        );
        assert_eq!(
            decode_nul(&disk_space_query_wide(&encode(r"\\.\PhysicalDrive0"))),
            r"\\.\PhysicalDrive0"
        );

        let vc_ok = format_windows_vc_runtime_check(&[
            ("vcruntime140.dll", true),
            ("vcruntime140_1.dll", true),
            ("msvcp140.dll", true),
        ]);
        assert_eq!(vc_ok.verdict, Verdict::Ok);

        let vc_missing =
            format_windows_vc_runtime_check(&[("vcruntime140.dll", true), ("msvcp140.dll", false)]);
        assert_eq!(vc_missing.verdict, Verdict::Warn);
        assert!(vc_missing.detail.contains("msvcp140.dll"));

        let root = temp_root("ancestor");
        let nested = root.join("does").join("not").join("exist");
        assert_eq!(nearest_existing_ancestor(&nested), Some(root.clone()));
        assert!(!nested.exists());
        let _ = fs::remove_dir_all(&root);
    }
}
