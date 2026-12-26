mod diagnostics_fakes;

use diagnostics_fakes::*;
use inflect_core::{
    DataPaths, DeliveryOutcome, DiagnosticsProcess, DictationOutcome, EngineStatus, FailureKind,
    HotkeyEventKind, HotkeyState, HotkeyTapKind, HotkeyTimestampUnit, InflectError, LastDelivery,
    ModelCapabilities, ModelId, ModelKind, ModelSource, ModelSpec, PermissionKind, PermissionState,
    RecordingTrigger, VocabEntry, VocabId, VocabSource,
};
use inflect_engine::{Engine, EngineAdapters, LogMode};
use std::fs;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

// Failure modes covered:
// 1. Engine fails to deduplicate repeated first-event notifications or omits chosen timestamp unit.
// 2. Repeated identical tap creation failures flood the log instead of logging once per reason change.
// 3. Pressing Escape while idle logs a hotkey.cancel event (keylogging a non-shortcut key).
// 4. Pressing Escape during an active dictation fails to cancel and log the cancel.
// 5. Absurd/mismatched hotkey timestamp saturates release_to_insert_ms to u32::MAX instead of absent/`invalid`.
// 6. Realistic wall-clock hotkey timestamps fail to record valid small latency values.
// 7. Dictation text or personal vocabulary leaks into diagnostics snapshot or log.
// 8. Log folder or log file has overly permissive Unix mode bits instead of 0700/0600.

#[test]
fn diagnostics_snapshot_and_log_observe_lifecycle_dedup_cancel_and_latency() {
    let paths = temp_paths("lifecycle");
    let perms = FakePermissions::new();
    let hotkey = FakeHotkey::new(HotkeyTapKind::Active);
    let audio = FakeAudio::new();
    let injector = FakeInjector::new(Ok(DeliveryOutcome::Pasted));
    let secret_sentence = "ZephyrQuartz secret banana transcript";
    let secret_vocab = "SuperSecretTermXYZ";

    let adapters = EngineAdapters {
        audio: Box::new(audio.clone()),
        stt: Box::new(FakeStt::ok(secret_sentence)),
        hotkey: Box::new(hotkey.clone()),
        injector: Box::new(injector.clone()),
        permissions: Box::new(perms.clone()),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(FakeSecrets),
        llm_factory: Arc::new(FakeLlmFactory),
        models: Arc::new(TestModels::at_path(
            &paths,
            paths.models_dir().join("test.gguf"),
        )),
        memory: Box::new(inflect_core::UnknownMemory),
    };

    let engine =
        Engine::with_adapters_and_log_mode(paths.clone(), adapters, LogMode::File).expect("engine");
    let observer = Arc::new(RecordingObserver::default());
    engine.set_observer(Some(observer.clone()));

    engine
        .create_vocab(VocabEntry {
            id: VocabId::new("v1"),
            term: secret_vocab.to_owned(),
            heard_as: vec!["super secret".to_owned()],
            source: VocabSource::Manual,
            enabled: true,
            hits: 0,
            in_names: Vec::new(),
        })
        .expect("create vocab");

    *hotkey.fail_start.lock().unwrap() =
        Some(InflectError::Permission(PermissionKind::InputMonitoring));
    // Repeated identical failures must log only once; a different failure logs again.
    assert!(engine.start().is_err());
    assert!(engine.start().is_err());
    assert!(engine.start().is_err());
    *hotkey.fail_start.lock().unwrap() = Some(InflectError::Deliver(
        "event tap creation failed despite granted permissions".to_owned(),
    ));
    assert!(engine.start().is_err());
    assert!(engine.start().is_err());
    let snap_failed = engine.diagnostics();
    assert_eq!(snap_failed.process, DiagnosticsProcess::App);
    assert_eq!(snap_failed.microphone, PermissionState::Granted);
    assert!(!snap_failed.accessibility_trusted);
    assert!(matches!(
        snap_failed.hotkey,
        HotkeyState::Failed { ref reason } if reason.kind() == FailureKind::Delivery
    ));

    perms.set(PermissionKind::Accessibility, PermissionState::Granted);
    perms.post_events.store(true, Ordering::Relaxed);
    *hotkey.fail_start.lock().unwrap() = None;
    engine.start().expect("start hotkey");

    hotkey.fire_first_event_hook(HotkeyTimestampUnit::MachTicks);
    hotkey.fire_first_event_hook(HotkeyTimestampUnit::Nanoseconds);
    hotkey.simulate_reenable();

    let snap_armed = engine.diagnostics();
    assert_eq!(
        snap_armed.hotkey,
        HotkeyState::Active {
            tap_kind: HotkeyTapKind::Active
        }
    );
    assert!(snap_armed.tap_received_event);
    assert_eq!(snap_armed.tap_reenable_count, 1);

    // Escape while idle must not be logged; Escape during recording must cancel and log once.
    hotkey.emit(HotkeyEventKind::Cancel, now_epoch_ms());
    hotkey.emit(HotkeyEventKind::Cancel, now_epoch_ms());
    let _ = engine.diagnostics();

    audio.push(speech_samples(4_000));
    hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
    observer.wait_status(|s| matches!(s, EngineStatus::Recording { .. }));
    hotkey.emit(HotkeyEventKind::Cancel, now_epoch_ms());
    let snap_cancelled = engine.diagnostics();
    assert_eq!(
        snap_cancelled.last_dictation.as_ref().map(|d| d.outcome),
        Some(DictationOutcome::Cancelled)
    );

    // Full dictation with realistic wall-clock timestamps records valid small latencies.
    audio.push(speech_samples(4_000));
    hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
    thread::sleep(Duration::from_millis(80));
    hotkey.emit(HotkeyEventKind::Up, now_epoch_ms());

    let finished = observer.wait_finished();
    let snap_after = engine.diagnostics();
    assert!(snap_after.speech_model_loaded);
    let last = snap_after.last_dictation.as_ref().expect("last dictation");
    assert_eq!(last.outcome, DictationOutcome::Completed);
    assert!(last.audio_ms > 0);
    assert_eq!(last.stt_ms, Some(17));
    assert!(
        last.release_to_insert_ms.is_some_and(|ms| ms < 5_000),
        "expected realistic release_to_insert_ms, got {:?}",
        last.release_to_insert_ms
    );
    assert_eq!(
        last.char_count as usize,
        finished.final_text.chars().count()
    );
    assert_eq!(last.delivery, LastDelivery::Pasted);

    // Clipboard fallback records Delivery failure kind in snapshot and log.
    *injector.mode.lock().unwrap() =
        Err(InflectError::Deliver("paste failed synthetic".to_owned()));
    audio.push(speech_samples(4_000));
    hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
    thread::sleep(Duration::from_millis(80));
    hotkey.emit(HotkeyEventKind::Up, now_epoch_ms());
    let _ = observer.wait_finished();

    let snap_fallback = engine.diagnostics();
    let last_fb = snap_fallback.last_dictation.as_ref().expect("fallback");
    assert!(matches!(
        last_fb.delivery,
        LastDelivery::Clipboard { reason: Some(ref r) }
            if r.kind() == FailureKind::Delivery && r.detail().contains("paste failed synthetic")
    ));

    // Absurd cross-clock timestamp (uptime ms instead of epoch ms) is absent and logged `invalid`.
    *injector.mode.lock().unwrap() = Ok(DeliveryOutcome::Pasted);
    audio.push(speech_samples(4_000));
    hotkey.emit(HotkeyEventKind::Down, 1_000);
    thread::sleep(Duration::from_millis(80));
    hotkey.emit(HotkeyEventKind::Up, 1_300);
    let absurd_entry = observer.wait_finished();
    assert_eq!(absurd_entry.timings.key_down_to_first_sample_ms, None);
    assert_eq!(absurd_entry.timings.release_to_insert_ms, None);

    let snap_absurd = engine.diagnostics();
    assert_eq!(
        snap_absurd
            .last_dictation
            .as_ref()
            .and_then(|d| d.release_to_insert_ms),
        None
    );

    engine.unload_models().expect("unload");
    let snap_json = engine.diagnostics_json().expect("snapshot json");
    engine.shutdown().expect("shutdown");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir_mode = fs::metadata(paths.logs_dir()).unwrap().permissions().mode() & 0o777;
        let file_mode = fs::metadata(paths.log_path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
    }

    let log_text = fs::read_to_string(paths.log_path()).expect("read inflect.log");
    let records = parse_log_lines(&log_text);

    assert!(records.iter().any(|r| {
        r.event == "readiness" && r.fields.get("trigger").map(String::as_str) == Some("launch")
    }));
    assert!(records.iter().any(|r| {
        r.event == "readiness" && r.fields.get("trigger").map(String::as_str) == Some("changed")
    }));
    let tap_failures: Vec<_> = records
        .iter()
        .filter(|r| r.event == "hotkey.tap_failed")
        .collect();
    assert_eq!(
        tap_failures.len(),
        2,
        "repeated identical tap failures must be deduplicated, got:\n{log_text}"
    );
    assert_eq!(
        tap_failures[0]
            .fields
            .get("reason_kind")
            .map(String::as_str),
        Some("permission")
    );
    assert_eq!(
        tap_failures[1]
            .fields
            .get("reason_kind")
            .map(String::as_str),
        Some("delivery")
    );
    assert!(records.iter().any(|r| {
        r.event == "hotkey.tap_created"
            && r.fields.get("tap_kind").map(String::as_str) == Some("active")
    }));
    let first_events: Vec<_> = records
        .iter()
        .filter(|r| r.event == "hotkey.first_event")
        .collect();
    assert_eq!(
        first_events.len(),
        1,
        "engine must deduplicate first_event even when listener fires hook twice"
    );
    assert_eq!(
        first_events[0]
            .fields
            .get("timestamp_unit")
            .map(String::as_str),
        Some("mach_ticks")
    );
    assert!(records.iter().any(|r| {
        r.event == "hotkey.reenabled"
            && r.fields.get("tap_reenable_count").map(String::as_str) == Some("1")
    }));
    assert_eq!(
        records
            .iter()
            .filter(|r| r.event == "hotkey.cancel")
            .count(),
        1,
        "idle Escape presses must not be logged as hotkey.cancel:\n{log_text}"
    );
    assert_eq!(
        records
            .iter()
            .filter(|r| r.event == "dictation.cancelled")
            .count(),
        1
    );
    assert!(records.iter().any(|r| {
        r.event == "dictation.first_audio"
            && r.fields
                .get("key_down_to_first_sample_ms")
                .map(String::as_str)
                == Some("invalid")
    }));
    assert!(records.iter().any(|r| {
        r.event == "dictation.delivered"
            && r.fields.get("release_to_insert_ms").map(String::as_str) == Some("invalid")
    }));
    assert!(!log_text.contains("4294967295"));
    assert!(!snap_json.contains("4294967295"));

    for forbidden in ["ZephyrQuartz", "banana", secret_vocab, "super secret"] {
        assert!(!log_text.contains(forbidden), "{forbidden} leaked in log");
        assert!(
            !snap_json.contains(forbidden),
            "{forbidden} leaked in snapshot"
        );
    }

    let _ = fs::remove_dir_all(paths.root());
}

/// Waits until what the engine has logged so far satisfies `done`.
fn wait_for_log(paths: &DataPaths, what: &str, done: impl Fn(&[ParsedLogLine]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done(&parse_log_lines(
        &fs::read_to_string(paths.log_path()).unwrap_or_default(),
    )) {
        assert!(Instant::now() < deadline, "the log never showed {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

// Failure modes covered:
// 1. Failed redirect download logs `?sig=SECRET123`, redirect path, or error response body.
// 2. Missing speech model load logs or snapshots the raw or canonicalized temp home path.
// 3. Remote LLM provider failure leaks HTTP response body into log or snapshot.

#[test]
fn failure_reasons_redact_signed_download_urls_home_paths_and_provider_bodies() {
    let paths = temp_paths("privacy-failures");
    let missing_model_path = paths.models_dir().join("missing-speech-model.gguf");
    let raw_home_str = paths.root().to_string_lossy().into_owned();
    let canon_home_str = fs::canonicalize(paths.root())
        .ok()
        .map(|p| p.to_string_lossy().into_owned());

    let perms = FakePermissions::new();
    perms.set(PermissionKind::Accessibility, PermissionState::Granted);
    let hotkey = FakeHotkey::new(HotkeyTapKind::Active);
    let audio = FakeAudio::new();
    let stt = FakeStt::checking_file_on_disk();
    let fail_stt_slot = Arc::clone(&stt.fail_with);
    let models = TestModels::at_path(&paths, missing_model_path);

    let adapters = EngineAdapters {
        audio: Box::new(audio.clone()),
        stt: Box::new(stt),
        hotkey: Box::new(hotkey),
        injector: Box::new(FakeInjector::new(Ok(DeliveryOutcome::Pasted))),
        permissions: Box::new(perms),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(FakeSecrets),
        llm_factory: Arc::new(FakeLlmFactory),
        models: Arc::new(models),
        memory: Box::new(inflect_core::UnknownMemory),
    };

    let engine =
        Engine::with_adapters_and_log_mode(paths.clone(), adapters, LogMode::File).expect("engine");
    let observer = Arc::new(RecordingObserver::default());
    engine.set_observer(Some(observer.clone()));

    let (redirect_url, direct_403_url, server_handle) = spawn_signed_redirect_failure_server();
    for (id, url) in [
        ("signed-redirect-test", redirect_url),
        ("signed-403-test", direct_403_url),
    ] {
        let spec = ModelSpec {
            id: ModelId::new(id),
            kind: ModelKind::Speech,
            name: id.to_owned(),
            source: ModelSource::Url { url },
            sha256: None,
            size_bytes: 0,
            license: "MIT".to_owned(),
            languages: vec!["en".to_owned()],
            capabilities: ModelCapabilities::default(),
            description: None,
            recommended: false,
            benchmarks: None,
        };
        engine
            .start_model_spec_download(spec)
            .expect("start download");
    }
    observer.wait_error_count(2);
    let dl_failed_msg = observer.wait_download_failed();
    let _ = server_handle.join();
    assert!(
        !dl_failed_msg.contains("SECRET123") && !dl_failed_msg.contains("REDIRECT456"),
        "download progress message leaked secret: {dl_failed_msg}"
    );

    audio.push(speech_samples(4_000));
    engine
        .begin_dictation(RecordingTrigger::Hold)
        .expect("begin dictation");
    observer.wait_error_count(3);
    let snap_missing = engine.diagnostics();
    let snap_missing_json = engine.diagnostics_json().expect("snapshot json");
    let last_missing = snap_missing
        .last_dictation
        .as_ref()
        .expect("last dictation after missing model load");
    assert_eq!(last_missing.outcome, DictationOutcome::Failed);
    let missing_reason = last_missing
        .error_reason
        .as_ref()
        .expect("error_reason on failed dictation");
    assert_eq!(missing_reason.kind(), FailureKind::Stt);
    // The home folder becomes `~`. The rest of the path keeps the platform's separator.
    let redacted_model_path = if cfg!(windows) {
        r"~\models\missing-speech-model.gguf"
    } else {
        "~/models/missing-speech-model.gguf"
    };
    assert!(
        missing_reason.detail().contains(redacted_model_path),
        "expected home folder replaced with ~, got: {}",
        missing_reason.detail()
    );

    // The engine tries once more by itself, for the recording it kept. A dictation that begins
    // meanwhile would share the end of that load, which knows nothing of the next error.
    wait_for_log(&paths, "both loads of the missing model", |records| {
        records
            .iter()
            .filter(|r| r.event == "model.load_failed")
            .count()
            == 2
    });

    *fail_stt_slot.lock().unwrap() = Some(InflectError::Llm(
        "OpenAI server error (HTTP 500): {\"error\":{\"message\":\"PROVIDER_BODY_SECRET\"}}"
            .to_owned(),
    ));
    audio.push(speech_samples(4_000));
    engine
        .begin_dictation(RecordingTrigger::Hold)
        .expect("begin second dictation");
    observer.wait_error_count(4);
    let snap_provider_json = engine.diagnostics_json().expect("provider snapshot json");

    engine.shutdown().expect("shutdown");

    let log_text = fs::read_to_string(paths.log_path()).expect("read inflect.log");
    let records = parse_log_lines(&log_text);

    let mut forbidden = vec![
        "SECRET123".to_owned(),
        "REDIRECT456".to_owned(),
        "DOWNLOAD_BODY_SECRET".to_owned(),
        "PROVIDER_BODY_SECRET".to_owned(),
        raw_home_str,
    ];
    if let Some(canon) = canon_home_str {
        forbidden.push(canon);
    }

    for needle in &forbidden {
        assert!(
            !log_text.contains(needle),
            "forbidden string {needle:?} leaked in inflect.log:\n{log_text}"
        );
        assert!(
            !snap_missing_json.contains(needle),
            "forbidden string {needle:?} leaked in missing-model snapshot:\n{snap_missing_json}"
        );
        assert!(
            !snap_provider_json.contains(needle),
            "forbidden string {needle:?} leaked in provider-error snapshot:\n{snap_provider_json}"
        );
    }

    assert!(
        records.iter().any(|r| {
            r.event == "error"
                && r.fields.get("reason_kind").map(String::as_str) == Some("network")
                && r.fields
                    .get("reason")
                    .is_some_and(|detail| detail.contains("http://127.0.0.1"))
        }),
        "expected sanitized download error keeping scheme and host in log:\n{log_text}"
    );
    assert!(
        records.iter().any(|r| {
            r.event == "model.load_failed"
                && r.fields.get("reason_kind").map(String::as_str) == Some("stt")
                && r.fields
                    .get("reason")
                    .is_some_and(|detail| detail.contains("~/models/missing-speech-model.gguf"))
        }),
        "expected sanitized model.load_failed with ~ path in log:\n{log_text}"
    );
    assert!(
        records.iter().any(|r| {
            r.event == "dictation.failed"
                && r.fields.get("reason_kind").map(String::as_str) == Some("llm")
                && r.fields
                    .get("reason")
                    .is_some_and(|detail| detail.contains("OpenAI server error (HTTP 500)"))
        }),
        "expected sanitized provider error keeping status without body in log:\n{log_text}"
    );

    let _ = fs::remove_dir_all(paths.root());
}

// Failure modes covered:
// 1. Default engine (used by CLI) opens `inflect.log` for writing or creates `logs/` directory.

#[test]
fn disabled_log_mode_never_creates_log_file() {
    let paths = temp_paths("disabled-log");
    let adapters = EngineAdapters {
        audio: Box::new(FakeAudio::new()),
        stt: Box::new(FakeStt::ok("unused")),
        hotkey: Box::new(FakeHotkey::new(HotkeyTapKind::ListenOnly)),
        injector: Box::new(FakeInjector::new(Ok(DeliveryOutcome::CopiedToClipboard))),
        permissions: Box::new(FakePermissions::new()),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(FakeSecrets),
        llm_factory: Arc::new(FakeLlmFactory),
        models: Arc::new(TestModels::at_path(
            &paths,
            paths.models_dir().join("test.gguf"),
        )),
        memory: Box::new(inflect_core::UnknownMemory),
    };

    let engine = Engine::with_adapters(paths.clone(), adapters).expect("create engine");
    let snap = engine.diagnostics();
    assert_eq!(snap.process, DiagnosticsProcess::Cli);
    engine.shutdown().expect("shutdown");

    assert!(
        !paths.logs_dir().exists(),
        "CLI engine must not create logs/"
    );

    let _ = fs::remove_dir_all(paths.root());
}

fn engine_with(paths: &inflect_core::DataPaths, perms: &FakePermissions) -> Engine {
    let adapters = EngineAdapters {
        audio: Box::new(FakeAudio::new()),
        stt: Box::new(FakeStt::ok("unused")),
        hotkey: Box::new(FakeHotkey::new(HotkeyTapKind::ListenOnly)),
        injector: Box::new(FakeInjector::new(Ok(DeliveryOutcome::Pasted))),
        permissions: Box::new(perms.clone()),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(FakeSecrets),
        llm_factory: Arc::new(FakeLlmFactory),
        models: Arc::new(TestModels::at_path(
            paths,
            paths.models_dir().join("test.gguf"),
        )),
        memory: Box::new(inflect_core::UnknownMemory),
    };
    let engine =
        Engine::with_adapters_and_log_mode(paths.clone(), adapters, LogMode::File).expect("engine");
    // The engine asks for everything once as it starts. An answer means that is behind it.
    let _ = engine.status();
    engine
}

const EACH_ONCE: [&str; 4] = [
    "microphone",
    "accessibility",
    "input monitoring",
    "post events",
];

// Failure modes covered:
// 1. One look at the permissions asks macOS, 10 ms a question, for the same permission again.
// 2. The states or the status of that look are not the ones `check_permission` and `status` give.
#[test]
fn one_look_at_the_permissions_asks_for_each_once() {
    use PermissionState::{Denied, Granted, NotDetermined};
    let paths = temp_paths("access");
    let perms = FakePermissions::new();
    let engine = engine_with(&paths, &perms);
    for microphone in [Granted, Denied, NotDetermined] {
        for accessibility in [Granted, Denied] {
            for input_monitoring in [Granted, Denied] {
                perms.set(PermissionKind::Microphone, microphone);
                perms.set(PermissionKind::Accessibility, accessibility);
                perms.set(PermissionKind::InputMonitoring, input_monitoring);
                perms.take_asked();
                let (states, status) = engine.access().expect("engine runs");
                assert_eq!(perms.take_asked(), EACH_ONCE);
                for kind in [
                    PermissionKind::Microphone,
                    PermissionKind::Accessibility,
                    PermissionKind::InputMonitoring,
                ] {
                    assert_eq!(states.get(kind), engine.check_permission(kind));
                    assert_eq!(perms.take_asked(), EACH_ONCE, "check_permission({kind:?})");
                }
                assert_eq!(status, engine.status());
                assert_eq!(
                    status,
                    if microphone == Granted {
                        EngineStatus::Ready
                    } else {
                        EngineStatus::NeedsPermission(PermissionKind::Microphone)
                    }
                );
            }
        }
    }
    engine.shutdown().expect("shutdown");
    assert_eq!(engine.access(), None, "no made-up answer after shutdown");
    let _ = fs::remove_dir_all(paths.root());
}

// Failure modes covered:
// 1. A permission that changed is missing from the log, or in it twice.
// 2. The log takes the states from another read than the one the app got.
#[test]
fn a_look_at_the_permissions_logs_what_changed_once() {
    let paths = temp_paths("access-log");
    let perms = FakePermissions::new();
    let engine = engine_with(&paths, &perms);
    for (kind, state) in [
        (PermissionKind::Accessibility, PermissionState::Granted),
        (PermissionKind::Microphone, PermissionState::Denied),
        (PermissionKind::InputMonitoring, PermissionState::Granted),
        (PermissionKind::Microphone, PermissionState::Granted),
    ] {
        perms.set(kind, state);
        for _ in 0..3 {
            let (states, _) = engine.access().expect("engine runs");
            assert_eq!(states.get(kind), state);
        }
    }
    engine.shutdown().expect("shutdown");
    let log = parse_log_lines(&fs::read_to_string(paths.log_path()).expect("read log"));
    let readiness: Vec<_> = log
        .iter()
        .filter(|line| line.event == "readiness")
        .map(|line| {
            let field = |name: &str| line.fields.get(name).map_or("missing", String::as_str);
            [
                field("trigger"),
                field("microphone"),
                field("accessibility_trusted"),
                field("listen_event_access"),
            ]
        })
        .collect();
    assert_eq!(
        readiness,
        [
            ["launch", "granted", "false", "false"],
            ["changed", "granted", "true", "false"],
            ["changed", "denied", "true", "false"],
            ["changed", "denied", "true", "true"],
            ["changed", "granted", "true", "true"],
        ]
    );
    let _ = fs::remove_dir_all(paths.root());
}

// Failure mode covered: a dictation starts on what an earlier look at the permissions said, and
// records silence after the microphone was turned off in System Settings.
#[test]
fn a_dictation_asks_for_the_microphone_itself() {
    let paths = temp_paths("access-dictation");
    let perms = FakePermissions::new();
    let engine = engine_with(&paths, &perms);
    let (states, status) = engine.access().expect("engine runs");
    assert_eq!(states.microphone, PermissionState::Granted);
    assert_eq!(status, EngineStatus::Ready);
    perms.set(PermissionKind::Microphone, PermissionState::Denied);
    perms.take_asked();
    assert!(matches!(
        engine.begin_dictation(RecordingTrigger::Hold),
        Err(InflectError::Permission(PermissionKind::Microphone))
    ));
    assert_eq!(perms.take_asked().first(), Some(&"microphone"));
    engine.shutdown().expect("shutdown");
    let _ = fs::remove_dir_all(paths.root());
}
