use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

static PASTEBOARD_SEQ: AtomicU64 = AtomicU64::new(0);

/// Resolves `inflect` (preferring `CARGO_BIN_EXE_inflect` when present on the current machine,
/// and falling back to sibling/parent directories of the test executable when cross-compiled tests
/// run in a separate environment such as Wine).
fn inflect_bin() -> PathBuf {
    let compiled = PathBuf::from(env!("CARGO_BIN_EXE_inflect"));
    if compiled.is_file() {
        return compiled;
    }
    let bin_name = format!("inflect{}", std::env::consts::EXE_SUFFIX);
    if let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        for candidate in [
            exe_dir.join(&bin_name),
            exe_dir
                .parent()
                .map(|p| p.join(&bin_name))
                .unwrap_or_else(|| exe_dir.join(&bin_name)),
        ] {
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    compiled
}

/// Launches the CLI with clipboard-only delivery pointed at a private pasteboard, so running the
/// tests never replaces what the person last copied. Each launch gets its own pasteboard: a write
/// fails when another process takes the same pasteboard between its clear and its write.
fn inflect_cmd() -> Command {
    let mut cmd = Command::new(inflect_bin());
    cmd.env(
        "INFLECT_PASTEBOARD",
        format!(
            "app.inflect.tests.{}.{}",
            std::process::id(),
            PASTEBOARD_SEQ.fetch_add(1, Ordering::Relaxed)
        ),
    );
    cmd
}

fn temp_dir(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "inflect-cli-e2e-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn run_cli(home: &PathBuf, args: &[&str]) -> std::process::Output {
    inflect_cmd()
        .env("INFLECT_HOME", home)
        .args(args)
        .output()
        .expect("run inflect cli")
}

fn names_in(dir: &PathBuf) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn commands_that_do_not_touch_history_write_no_history_file() {
    let root = temp_dir("no-history");
    let home = root.join("home");
    fs::create_dir_all(&home).unwrap();

    let doctor = run_cli(&home, &["doctor"]);
    assert!(
        doctor.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&doctor.stderr)
    );
    assert_eq!(
        names_in(&home),
        Vec::<String>::new(),
        "doctor wrote into an empty home"
    );

    let set = run_cli(&home, &["config", "set", "mode", "raw"]);
    assert!(set.status.success());
    assert_eq!(
        names_in(&home),
        ["settings.json"],
        "a settings write left a History file"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn doctor_prints_human_checks_json_snapshot_and_reads_app_log_read_only() {
    let root = temp_dir("doctor");
    let home = root.join("home");
    let shared_models = root.join("shared-models");

    // 1. `doctor --json` outputs valid snapshot JSON and never creates logs/.
    let json_out = run_cli(
        &home,
        &[
            "--models-dir",
            shared_models.to_str().unwrap(),
            "doctor",
            "--json",
        ],
    );
    assert!(
        json_out.status.success(),
        "doctor --json failed: {}",
        String::from_utf8_lossy(&json_out.stderr)
    );
    let json_stdout = String::from_utf8_lossy(&json_out.stdout);
    let json: Value = serde_json::from_str(&json_stdout)
        .unwrap_or_else(|err| panic!("doctor --json must be valid JSON ({err}): {json_stdout}"));

    assert_eq!(json["process"], "cli");
    assert!(
        matches!(
            json["microphone"].as_str(),
            Some("granted" | "denied" | "not_determined")
        ),
        "unexpected microphone field: {json}"
    );
    assert!(json["accessibility_trusted"].is_boolean());
    assert!(json["listen_event_access"].is_boolean());
    assert!(json["post_event_access"].is_boolean());
    assert!(json["secure_keyboard_input"].is_boolean());
    assert_eq!(json["hotkey"]["state"], "not_started");
    assert_eq!(json["tap_received_event"], false);
    assert_eq!(json["tap_reenable_count"], 0);
    assert!(json.get("speech_model").is_some());
    assert_eq!(json["speech_model_loaded"], false);
    assert!(json["last_dictation"].is_null());

    let log_dir = home.join("logs");
    assert!(
        !log_dir.exists(),
        "CLI doctor --json must never create logs/ directory"
    );

    // 2. `doctor` without --json restores human verdicts and still does not create logs/.
    let text_out = run_cli(
        &home,
        &["--models-dir", shared_models.to_str().unwrap(), "doctor"],
    );
    assert!(
        text_out.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&text_out.stderr)
    );
    let text_stdout = String::from_utf8_lossy(&text_out.stdout);
    for section in [
        "data_paths",
        "permission.microphone",
        "devices",
        "model",
        "stores",
        "engine_status",
        "app_log.readiness",
        "app_log.dictation",
    ] {
        assert!(
            text_stdout.contains(section),
            "missing {section} in doctor output:\n{text_stdout}"
        );
    }
    assert!(
        !log_dir.exists(),
        "CLI doctor must never create logs/ directory"
    );

    // 3. When an app log exists, `doctor` prints its latest readiness & dictation lines without modifying it.
    fs::create_dir_all(&log_dir).unwrap();
    let log_path = log_dir.join("inflect.log");
    let app_log_bytes = concat!(
        "2026-12-19T10:00:00.000Z event=readiness trigger=launch microphone=granted accessibility_trusted=false\n",
        "2026-12-19T10:00:05.000Z event=readiness trigger=changed microphone=granted accessibility_trusted=true\n",
        "2026-12-19T10:01:00.000Z event=dictation.delivered session=1 outcome=completed release_to_insert_ms=2 delivery=pasted\n",
    );
    fs::write(&log_path, app_log_bytes).unwrap();

    let with_log_out = run_cli(
        &home,
        &["--models-dir", shared_models.to_str().unwrap(), "doctor"],
    );
    assert!(with_log_out.status.success());
    let with_log_stdout = String::from_utf8_lossy(&with_log_out.stdout);
    assert!(with_log_stdout.contains("from app log"));
    assert!(
        with_log_stdout.contains("trigger=changed microphone=granted accessibility_trusted=true"),
        "expected latest readiness line from app log:\n{with_log_stdout}"
    );
    assert!(
        with_log_stdout.contains("event=dictation.delivered session=1 outcome=completed"),
        "expected latest dictation line from app log:\n{with_log_stdout}"
    );
    assert_eq!(
        fs::read_to_string(&log_path).unwrap(),
        app_log_bytes,
        "CLI doctor must leave app log untouched"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn doctor_says_which_store_cannot_be_read() {
    for (file, field) in [("vocab.json", "vocab"), ("history.jsonl", "history")] {
        let root = temp_dir("doctor-unreadable");
        let home = root.join("home");
        // A folder in the file's place cannot be read on any system.
        fs::create_dir_all(home.join(file)).unwrap();
        let out = run_cli(&home, &["doctor"]);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stores = stdout
            .lines()
            .find(|line| line.contains(" stores "))
            .unwrap_or_else(|| panic!("no stores line:\n{stdout}"));
        assert!(stores.starts_with("[FAIL"), "{stores}");
        assert!(stores.contains(&format!("{field}=unreadable")), "{stores}");
        let _ = fs::remove_dir_all(&root);
    }
}

#[test]
fn config_modes_vocab_and_models_commands_persist_across_invocations() {
    let root = temp_dir("mgmt");
    let home = root.join("home");

    // Modes list shows built-ins and active marker.
    let modes_out = run_cli(&home, &["modes", "list"]);
    assert!(modes_out.status.success());
    let modes_stdout = String::from_utf8_lossy(&modes_out.stdout);
    let listed: Vec<&str> = modes_stdout
        .lines()
        .filter_map(|line| {
            line.get(2..)
                .and_then(|rest| rest.split_whitespace().next())
        })
        .collect();
    assert_eq!(
        listed,
        ["casual", "clean", "professional", "prompt"],
        "{modes_stdout}"
    );

    // Raw left the list and still writes every word.
    let raw = run_cli(&home, &["polish", "um hello there", "--mode", "raw"]);
    assert!(
        raw.status.success(),
        "polish --mode raw failed: {}",
        String::from_utf8_lossy(&raw.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&raw.stdout).lines().next(),
        Some("um hello there")
    );

    // Config set & get persist across invocations.
    let set_mode = run_cli(&home, &["config", "set", "mode", "raw"]);
    assert!(
        set_mode.status.success(),
        "config set mode failed: {}",
        String::from_utf8_lossy(&set_mode.stderr)
    );
    let get_mode = run_cli(&home, &["config", "get", "mode"]);
    assert!(get_mode.status.success());
    assert_eq!(String::from_utf8_lossy(&get_mode.stdout).trim(), "raw");

    let set_timeout = run_cli(&home, &["config", "set", "llm_timeout_ms", "1500"]);
    assert!(set_timeout.status.success());
    let get_timeout = run_cli(&home, &["config", "get", "llm_timeout_ms"]);
    assert_eq!(String::from_utf8_lossy(&get_timeout.stdout).trim(), "1500");

    let set_idle = run_cli(
        &home,
        &["config", "set", "warm.unload_after_idle_secs", "none"],
    );
    assert!(set_idle.status.success());
    let get_idle = run_cli(&home, &["config", "get", "warm.unload_after_idle_secs"]);
    assert_eq!(String::from_utf8_lossy(&get_idle.stdout).trim(), "none");

    // Updates default to the build's channel (stable in dev) and auto_check on.
    let get_chan = run_cli(&home, &["config", "get", "updates.channel"]);
    assert!(get_chan.status.success());
    assert_eq!(String::from_utf8_lossy(&get_chan.stdout).trim(), "stable");
    let set_chan = run_cli(&home, &["config", "set", "updates.channel", "nightly"]);
    assert!(set_chan.status.success());
    let get_chan = run_cli(&home, &["config", "get", "updates.channel"]);
    assert_eq!(String::from_utf8_lossy(&get_chan.stdout).trim(), "nightly");

    let get_auto = run_cli(&home, &["config", "get", "updates.auto_check"]);
    assert!(get_auto.status.success());
    assert_eq!(String::from_utf8_lossy(&get_auto.stdout).trim(), "true");
    let set_auto = run_cli(&home, &["config", "set", "updates.auto_check", "false"]);
    assert!(set_auto.status.success());
    let get_auto = run_cli(&home, &["config", "get", "updates.auto_check"]);
    assert_eq!(String::from_utf8_lossy(&get_auto.stdout).trim(), "false");

    let bad_chan = run_cli(&home, &["config", "set", "updates.channel", "beta"]);
    assert!(!bad_chan.status.success());

    // `config list` prints every described setting with kind, current value, and default.
    let list_out = run_cli(&home, &["config", "list"]);
    assert!(
        list_out.status.success(),
        "config list failed: {}",
        String::from_utf8_lossy(&list_out.stderr)
    );
    let list_stdout = String::from_utf8_lossy(&list_out.stdout);
    assert!(list_stdout.starts_with("ID"), "{list_stdout}");
    for expected in [
        "sounds",
        "updates.channel",
        "app_styles.enabled",
        "warm.unload_after_idle_secs",
        "history.retention_days",
        "nightly",
        "stable",
    ] {
        assert!(
            list_stdout.contains(expected),
            "missing '{expected}' in `inflect config list`:\n{list_stdout}"
        );
    }

    // Invalid config key fails cleanly.
    let bad_key = run_cli(&home, &["config", "set", "does.not.exist", "1"]);
    assert!(!bad_key.status.success());

    // Only the app can register itself with the system.
    let login = run_cli(&home, &["config", "set", "launch_at_login", "true"]);
    assert!(!login.status.success());
    assert!(String::from_utf8_lossy(&login.stderr).contains("Onset app"));

    // Default hotkey matches the platform default (Right Control on Windows, Right Option elsewhere).
    let get_hotkey = run_cli(&home, &["config", "get", "hotkey"]);
    assert!(get_hotkey.status.success());
    #[cfg(target_os = "windows")]
    let expected_hotkey = "Right Control";
    #[cfg(not(target_os = "windows"))]
    let expected_hotkey = "Right Option";
    assert_eq!(
        String::from_utf8_lossy(&get_hotkey.stdout).trim(),
        expected_hotkey
    );

    // Vocab add, polish in clean & raw & professional fallback modes, list hits, rm.
    let add_vocab = run_cli(
        &home,
        &[
            "vocab",
            "add",
            "NoteSector",
            "--heard",
            "note secret",
            "--heard",
            "note speaker",
            "--id",
            "v-note",
        ],
    );
    assert!(
        add_vocab.status.success(),
        "vocab add failed: {}",
        String::from_utf8_lossy(&add_vocab.stderr)
    );

    let polish_clean = run_cli(
        &home,
        &[
            "polish",
            "um so like open note secret and check the the errors",
            "--mode",
            "clean",
        ],
    );
    assert!(
        polish_clean.status.success(),
        "polish clean failed: {}",
        String::from_utf8_lossy(&polish_clean.stderr)
    );
    let clean_stdout = String::from_utf8_lossy(&polish_clean.stdout);
    let clean_first_line = clean_stdout.lines().next().unwrap_or("");
    assert!(
        clean_first_line.contains("NoteSector"),
        "expected NoteSector in clean polish: {clean_stdout}"
    );
    assert!(
        !clean_first_line.contains("um ")
            && !clean_first_line.contains(" like ")
            && !clean_first_line.contains("the the"),
        "expected fillers and stutter removed in clean polish: {clean_stdout}"
    );
    assert!(clean_stdout.contains("backend=rules"));

    let polish_raw = run_cli(
        &home,
        &[
            "polish",
            "um so like open note secret and check the the errors",
            "--mode",
            "raw",
        ],
    );
    assert!(
        polish_raw.status.success(),
        "polish raw failed: {}",
        String::from_utf8_lossy(&polish_raw.stderr)
    );
    let raw_stdout = String::from_utf8_lossy(&polish_raw.stdout);
    let raw_first_line = raw_stdout.lines().next().unwrap_or("");
    assert_eq!(
        raw_first_line,
        "um so like open NoteSector and check the the errors"
    );

    let polish_pro = run_cli(
        &home,
        &["polish", "um open note secret", "--mode", "professional"],
    );
    assert!(polish_pro.status.success());
    let pro_stdout = String::from_utf8_lossy(&polish_pro.stdout);
    assert_eq!(pro_stdout.lines().next().unwrap_or(""), "Open NoteSector.");
    assert!(pro_stdout.contains("backend=rules"));

    let list_vocab = run_cli(&home, &["vocab", "list"]);
    assert!(list_vocab.status.success());
    let vocab_stdout = String::from_utf8_lossy(&list_vocab.stdout);
    assert!(vocab_stdout.contains("v-note"));
    assert!(vocab_stdout.contains("NoteSector"));
    assert!(vocab_stdout.contains("note secret"));
    assert!(
        vocab_stdout.contains("hits=3"),
        "expected 3 vocab hits after 3 polish runs: {vocab_stdout}"
    );

    let rm_vocab = run_cli(&home, &["vocab", "rm", "v-note"]);
    assert!(rm_vocab.status.success());
    let list_vocab_after = run_cli(&home, &["vocab", "list"]);
    assert!(!String::from_utf8_lossy(&list_vocab_after.stdout).contains("v-note"));

    // Models import a local GGUF file, verify in list, select, and rm.
    let local_gguf = root.join("tiny-whisper.gguf");
    let mut gguf = Vec::new();
    gguf.extend_from_slice(b"GGUF");
    gguf.extend_from_slice(&3_u32.to_le_bytes());
    gguf.extend_from_slice(&0_u64.to_le_bytes());
    gguf.extend_from_slice(&1_u64.to_le_bytes());
    let key = b"general.architecture";
    gguf.extend_from_slice(&(key.len() as u64).to_le_bytes());
    gguf.extend_from_slice(key);
    gguf.extend_from_slice(&8_u32.to_le_bytes()); // GGUF_TYPE_STRING
    let val = b"whisper";
    gguf.extend_from_slice(&(val.len() as u64).to_le_bytes());
    gguf.extend_from_slice(val);
    fs::write(&local_gguf, &gguf).expect("write minimal gguf");

    let import_model = run_cli(&home, &["models", "import", local_gguf.to_str().unwrap()]);
    assert!(
        import_model.status.success(),
        "models import failed: {}",
        String::from_utf8_lossy(&import_model.stderr)
    );
    let imported_stdout = String::from_utf8_lossy(&import_model.stdout);
    assert!(
        imported_stdout.contains("local-tiny-whisper"),
        "unexpected import output: {imported_stdout}"
    );

    let models_list = run_cli(&home, &["models", "list"]);
    assert!(models_list.status.success());
    let list_stdout = String::from_utf8_lossy(&models_list.stdout);
    assert!(list_stdout.contains("4 speech, 3 llm"));
    assert!(list_stdout.contains("local-tiny-whisper"));
    // Models that are not installed are listed too.
    assert!(list_stdout.contains("cohere-transcribe-2.0-nano"));
    assert!(list_stdout.contains("whisper-large-v3-turbo"));

    let rm_model = run_cli(&home, &["models", "rm", "local-tiny-whisper"]);
    assert!(
        rm_model.status.success(),
        "models rm failed: {}",
        String::from_utf8_lossy(&rm_model.stderr)
    );
    assert!(
        local_gguf.is_file(),
        "removing imported model must keep external file"
    );

    // Selecting missing/uninstalled model fails cleanly.
    let use_model = run_cli(&home, &["models", "use", "nonexistent"]);
    assert!(!use_model.status.success());

    // Listen without a configured model exits cleanly with an error (does not hang).
    let listen_out = run_cli(&home, &["listen"]);
    assert!(!listen_out.status.success());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn bench_runs_each_mode_with_repeats_models_dir_and_p95_fields() {
    let root = temp_dir("bench-modes");
    let home = root.join("home");
    let shared_models = root.join("shared-models");
    let fixtures_dir = root.join("fixtures");
    let report_dir = root.join("report");
    fs::create_dir_all(&fixtures_dir).unwrap();
    fs::write(fixtures_dir.join("sample.txt"), "Hello world.\n").unwrap();
    let sample_rate: u32 = 16_000;
    let num_samples: usize = 1_600;
    let data_bytes = (num_samples * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..num_samples {
        let t = i as f32 / sample_rate as f32;
        let sample = ((t * 440.0 * std::f32::consts::TAU).sin() * 0.25 * i16::MAX as f32) as i16;
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    fs::write(fixtures_dir.join("sample.wav"), wav).unwrap();

    let out = run_cli(
        &home,
        &[
            "--models-dir",
            shared_models.to_str().unwrap(),
            "bench",
            fixtures_dir.to_str().unwrap(),
            "--report",
            report_dir.to_str().unwrap(),
            "--repeat",
            "3",
        ],
    );
    assert!(
        out.status.success(),
        "bench failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let json: Value =
        serde_json::from_str(&fs::read_to_string(report_dir.join("report.json")).unwrap())
            .expect("valid bench json");
    assert_eq!(json["models_dir"], shared_models.to_string_lossy().as_ref());
    assert_eq!(json["repeat"], 3);
    assert_eq!(json["summary"]["total_fixtures"], 1);
    assert_eq!(json["summary"]["total_runs"], 12);
    assert_eq!(json["summary"]["by_mode"].as_array().unwrap().len(), 4);
    assert!(json["summary"].get("p95_stt_ms").is_some());
    assert!(json["summary"].get("p95_polish_ms").is_some());
    assert!(json["summary"].get("p95_release_to_insert_ms").is_some());
    assert_eq!(json["fixtures"].as_array().unwrap().len(), 4);

    let md = fs::read_to_string(report_dir.join("report.md")).unwrap();
    assert!(md.contains("p95"), "expected p95 in report.md: {md}");
    assert!(
        md.contains("| Mode |"),
        "expected per-mode table in report.md: {md}"
    );
    assert!(
        md.contains("| sample |"),
        "expected sample row in report.md: {md}"
    );

    // Repeat == 0 must be rejected.
    let bad_repeat = run_cli(
        &home,
        &[
            "bench",
            fixtures_dir.to_str().unwrap(),
            "--report",
            report_dir.to_str().unwrap(),
            "--repeat",
            "0",
        ],
    );
    assert!(!bad_repeat.status.success());

    let _ = fs::remove_dir_all(&root);
}
