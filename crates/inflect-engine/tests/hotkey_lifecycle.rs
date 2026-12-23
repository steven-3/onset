#[allow(dead_code)]
mod diagnostics_fakes;

use diagnostics_fakes::*;
use inflect_core::{
    DeliveryOutcome, DictationOutcome, EngineStatus, HotkeyBinding, HotkeyEvent, HotkeyEventKind,
    HotkeyListener, HotkeyState, HotkeyTapCheck, HotkeyTapKind, HotkeyTapStats, InflectError,
    LastDelivery, PermissionKind, PermissionState, RecordingTrigger, Result,
};
use inflect_engine::{Engine, EngineAdapters, SettingsStore};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type HotkeyCb = Arc<dyn Fn(HotkeyEvent) + Send + Sync>;

#[derive(Clone)]
struct LifecycleHotkey {
    tap_kind: HotkeyTapKind,
    started: Arc<AtomicBool>,
    active_binding: Arc<Mutex<Option<HotkeyBinding>>>,
    active_callback: Arc<Mutex<Option<HotkeyCb>>>,
    callbacks: Arc<Mutex<Vec<HotkeyCb>>>,
    emit_during_stop: Arc<Mutex<Option<HotkeyEvent>>>,
    reject_update: Arc<Mutex<Option<InflectError>>>,
    reject_validate: Arc<Mutex<Option<InflectError>>>,
    fail_rebuild: Arc<Mutex<Option<InflectError>>>,
}

impl LifecycleHotkey {
    fn new(tap_kind: HotkeyTapKind) -> Self {
        Self {
            tap_kind,
            started: Arc::new(AtomicBool::new(false)),
            active_binding: Arc::new(Mutex::new(None)),
            active_callback: Arc::new(Mutex::new(None)),
            callbacks: Arc::new(Mutex::new(Vec::new())),
            emit_during_stop: Arc::new(Mutex::new(None)),
            reject_update: Arc::new(Mutex::new(None)),
            reject_validate: Arc::new(Mutex::new(None)),
            fail_rebuild: Arc::new(Mutex::new(None)),
        }
    }

    fn callback_at(&self, index: usize) -> HotkeyCb {
        Arc::clone(&self.callbacks.lock().unwrap()[index])
    }

    fn active_binding(&self) -> Option<HotkeyBinding> {
        self.active_binding.lock().unwrap().clone()
    }

    fn emit(&self, event: HotkeyEvent) {
        if let Some(cb) = self.active_callback.lock().unwrap().as_ref() {
            cb(event);
        }
    }

    fn queue_on_next_stop(&self, event: HotkeyEvent) {
        *self.emit_during_stop.lock().unwrap() = Some(event);
    }
}

impl HotkeyListener for LifecycleHotkey {
    fn start(
        &mut self,
        binding: &HotkeyBinding,
        callback: Box<dyn Fn(HotkeyEvent) + Send + Sync>,
    ) -> Result<()> {
        let cb: HotkeyCb = Arc::from(callback);
        self.callbacks.lock().unwrap().push(Arc::clone(&cb));
        *self.active_binding.lock().unwrap() = Some(binding.clone());
        *self.active_callback.lock().unwrap() = Some(cb);
        self.started.store(true, Ordering::Release);
        Ok(())
    }

    fn update_binding(&mut self, binding: &HotkeyBinding) -> Result<()> {
        if let Some(err) = self.reject_update.lock().unwrap().clone() {
            return Err(err);
        }
        binding
            .validate()
            .map_err(|err| InflectError::Deliver(format!("invalid hotkey binding: {err}")))?;
        *self.active_binding.lock().unwrap() = Some(binding.clone());
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        let queued = self.emit_during_stop.lock().unwrap().take();
        if let Some(ev) = queued
            && let Some(cb) = self.active_callback.lock().unwrap().as_ref()
        {
            cb(ev);
        }
        self.started.store(false, Ordering::Release);
        *self.active_binding.lock().unwrap() = None;
        *self.active_callback.lock().unwrap() = None;
        Ok(())
    }

    fn tap_stats(&self) -> HotkeyTapStats {
        if !self.started.load(Ordering::Acquire) {
            return HotkeyTapStats::default();
        }
        HotkeyTapStats {
            tap_kind: Some(self.tap_kind),
            received_event: false,
            reenable_count: 0,
        }
    }

    fn validate_binding(&self, binding: &HotkeyBinding) -> Result<()> {
        if let Some(err) = self.reject_validate.lock().unwrap().clone() {
            return Err(err);
        }
        binding
            .validate()
            .map_err(|err| InflectError::Deliver(format!("invalid hotkey binding: {err}")))
    }

    fn ensure_active(&mut self) -> Result<HotkeyTapCheck> {
        let Some(err) = self.fail_rebuild.lock().unwrap().take() else {
            return Ok(HotkeyTapCheck::AlreadyEnabled);
        };
        let old_callback = self.active_callback.lock().unwrap().take();
        self.started.store(false, Ordering::Release);
        *self.active_binding.lock().unwrap() = None;
        if let Some(cb) = old_callback {
            cb(HotkeyEvent {
                kind: HotkeyEventKind::Up,
                at_ms: now_epoch_ms(),
            });
        }
        Err(err)
    }
}

fn build_engine(label: &str, hotkey: LifecycleHotkey) -> (Engine, inflect_core::DataPaths) {
    build_engine_with_audio(label, hotkey, FakeAudio::new())
}

fn build_engine_with_audio(
    label: &str,
    hotkey: LifecycleHotkey,
    audio: FakeAudio,
) -> (Engine, inflect_core::DataPaths) {
    let paths = temp_paths(label);
    let perms = FakePermissions::new();
    perms.set(PermissionKind::Accessibility, PermissionState::Granted);
    perms.set(PermissionKind::InputMonitoring, PermissionState::Granted);
    perms.post_events.store(true, Ordering::Relaxed);

    let adapters = EngineAdapters {
        audio: Box::new(audio),
        stt: Box::new(FakeStt::ok("hello world")),
        hotkey: Box::new(hotkey),
        injector: Box::new(FakeInjector::new(Ok(DeliveryOutcome::Pasted))),
        permissions: Box::new(perms),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(FakeSecrets),
        llm_factory: Arc::new(FakeLlmFactory),
        models: Arc::new(TestModels::at_path(
            &paths,
            paths.models_dir().join("test.gguf"),
        )),
        memory: Box::new(inflect_core::UnknownMemory),
    };

    let engine = Engine::with_adapters(paths.clone(), adapters).expect("engine");
    (engine, paths)
}

#[test]
fn queued_or_retired_hotkey_events_do_not_start_or_disrupt_recording() {
    let hotkey = LifecycleHotkey::new(HotkeyTapKind::Active);
    let (engine, paths) = build_engine("hotkey-generation", hotkey.clone());

    engine.start().expect("first start");
    let first_cb = hotkey.callback_at(0);

    hotkey.queue_on_next_stop(HotkeyEvent {
        kind: HotkeyEventKind::Down,
        at_ms: now_epoch_ms(),
    });
    engine.stop().expect("first stop");
    assert_eq!(engine.diagnostics().hotkey, HotkeyState::NotStarted);
    assert_eq!(
        engine.status(),
        EngineStatus::Ready,
        "Down queued during stop must not start recording after listener stopped"
    );

    engine.start().expect("second start");
    hotkey.queue_on_next_stop(HotkeyEvent {
        kind: HotkeyEventKind::DoubleTap,
        at_ms: now_epoch_ms(),
    });
    engine.stop().expect("second stop");
    assert_eq!(engine.diagnostics().hotkey, HotkeyState::NotStarted);
    assert_eq!(
        engine.status(),
        EngineStatus::Ready,
        "DoubleTap queued during stop must not start recording after listener stopped"
    );

    engine.start().expect("third start");
    let current_cb = hotkey.callback_at(2);

    first_cb(HotkeyEvent {
        kind: HotkeyEventKind::Down,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Ready,
        "Down from retired listener generation must be ignored after restart"
    );

    first_cb(HotkeyEvent {
        kind: HotkeyEventKind::DoubleTap,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Ready,
        "DoubleTap from retired listener generation must be ignored after restart"
    );

    current_cb(HotkeyEvent {
        kind: HotkeyEventKind::Down,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }
    );

    first_cb(HotkeyEvent {
        kind: HotkeyEventKind::Up,
        at_ms: now_epoch_ms(),
    });
    first_cb(HotkeyEvent {
        kind: HotkeyEventKind::Cancel,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        },
        "Up/Cancel from retired listener must not end active recording"
    );

    current_cb(HotkeyEvent {
        kind: HotkeyEventKind::Cancel,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(wait_for_ready(&engine), EngineStatus::Ready);

    engine.shutdown().expect("shutdown");
    let _ = fs::remove_dir_all(paths.root());
}

#[test]
fn rejected_hotkey_binding_leaves_disk_memory_and_active_listener_unchanged() {
    let hotkey = LifecycleHotkey::new(HotkeyTapKind::Active);
    let (engine, paths) = build_engine("rejected-binding", hotkey.clone());

    engine.start().expect("start");
    let initial_binding = HotkeyBinding::parse("Control+Space").expect("valid binding");
    let mut initial_settings = engine.settings();
    initial_settings.hotkey = initial_binding.clone();
    initial_settings.sounds = true;
    engine
        .update_settings(initial_settings.clone())
        .expect("save initial valid binding");

    assert_eq!(hotkey.active_binding(), Some(initial_binding.clone()));
    assert_eq!(
        engine.diagnostics().hotkey,
        HotkeyState::Active {
            tap_kind: HotkeyTapKind::Active,
        }
    );

    let bad_binding = HotkeyBinding {
        modifiers: Vec::new(),
        key: Some("Space".to_owned()),
    };
    let mut rejected = initial_settings.clone();
    rejected.hotkey = bad_binding;
    rejected.sounds = false;

    let err = engine
        .update_settings(rejected)
        .expect_err("listener must reject invalid binding");
    assert!(matches!(err, InflectError::Deliver(_)));

    assert_eq!(
        engine.settings(),
        initial_settings,
        "in-memory settings must not change when binding is rejected"
    );

    let on_disk = SettingsStore::new(paths.settings_path())
        .load()
        .expect("load settings from disk");
    assert_eq!(
        on_disk, initial_settings,
        "settings on disk must keep the previous binding after rejection"
    );

    assert_eq!(
        engine.diagnostics().hotkey,
        HotkeyState::Active {
            tap_kind: HotkeyTapKind::Active,
        },
        "shortcut must still report Active after a rejected binding update"
    );
    assert_eq!(hotkey.active_binding(), Some(initial_binding.clone()));

    hotkey.emit(HotkeyEvent {
        kind: HotkeyEventKind::Down,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        },
        "previous shortcut must keep triggering dictation after a rejected update"
    );
    hotkey.emit(HotkeyEvent {
        kind: HotkeyEventKind::Cancel,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(wait_for_ready(&engine), EngineStatus::Ready);

    *hotkey.reject_update.lock().unwrap() = Some(InflectError::Deliver(
        "hotkey already registered by another app".to_owned(),
    ));
    let mut conflict = initial_settings.clone();
    conflict.hotkey = HotkeyBinding::parse("Option+Space").expect("valid binding");
    let conflict_err = engine
        .update_settings(conflict)
        .expect_err("platform rejection must fail update_settings");
    assert!(matches!(conflict_err, InflectError::Deliver(_)));
    assert_eq!(engine.settings(), initial_settings);
    assert_eq!(
        SettingsStore::new(paths.settings_path())
            .load()
            .expect("load settings from disk"),
        initial_settings
    );
    assert_eq!(
        engine.diagnostics().hotkey,
        HotkeyState::Active {
            tap_kind: HotkeyTapKind::Active,
        }
    );

    *hotkey.reject_update.lock().unwrap() = None;
    let mut accepted = initial_settings.clone();
    accepted.hotkey = HotkeyBinding::fn_key();
    engine
        .update_settings(accepted.clone())
        .expect("valid accepted binding succeeds");
    assert_eq!(engine.settings(), accepted);
    assert_eq!(
        SettingsStore::new(paths.settings_path())
            .load()
            .expect("load updated settings"),
        accepted
    );
    assert_eq!(hotkey.active_binding(), Some(HotkeyBinding::fn_key()));
    assert_eq!(
        engine.diagnostics().hotkey,
        HotkeyState::Active {
            tap_kind: HotkeyTapKind::Active,
        }
    );

    engine.shutdown().expect("shutdown");
    let _ = fs::remove_dir_all(paths.root());
}

fn wait_for_ready(engine: &Engine) -> EngineStatus {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let status = engine.status();
        if status == EngineStatus::Ready || Instant::now() >= deadline {
            return status;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn hold_recording_ends_when_the_tap_cannot_be_rebuilt() {
    let hotkey = LifecycleHotkey::new(HotkeyTapKind::Active);
    let audio = FakeAudio::new();
    let (engine, paths) =
        build_engine_with_audio("tap-rebuild-fails", hotkey.clone(), audio.clone());

    engine.start().expect("start");
    audio.push(speech_samples(4_000));
    hotkey.emit(HotkeyEvent {
        kind: HotkeyEventKind::Down,
        at_ms: now_epoch_ms(),
    });
    assert_eq!(
        engine.status(),
        EngineStatus::Recording {
            trigger: RecordingTrigger::Hold,
        }
    );

    std::thread::sleep(Duration::from_millis(80));

    *hotkey.fail_rebuild.lock().unwrap() = Some(InflectError::Deliver(
        "event tap could not be created".to_owned(),
    ));
    engine
        .ensure_hotkey_active()
        .expect_err("a failed tap rebuild must be reported");

    assert!(
        matches!(engine.diagnostics().hotkey, HotkeyState::Failed { .. }),
        "shortcut must report as failed after the rebuild fails"
    );
    assert!(
        !matches!(engine.status(), EngineStatus::Recording { .. }),
        "a hold recording must end when the listener that would report the release is gone, got {:?}",
        engine.status()
    );
    assert_eq!(
        wait_for_ready(&engine),
        EngineStatus::Ready,
        "the ended recording must run to completion"
    );
    let last = engine
        .diagnostics()
        .last_dictation
        .expect("the ended recording must be recorded as a dictation");
    assert_eq!(
        last.outcome,
        DictationOutcome::Completed,
        "what was said before the listener failed must be transcribed, not discarded"
    );
    assert_eq!(last.char_count as usize, "hello world".chars().count());
    assert_eq!(last.delivery, LastDelivery::Pasted);

    engine.shutdown().expect("shutdown");
    let _ = fs::remove_dir_all(paths.root());
}

#[test]
fn binding_the_listener_rejects_is_not_saved_while_the_shortcut_is_stopped() {
    let hotkey = LifecycleHotkey::new(HotkeyTapKind::Active);
    let (engine, paths) = build_engine("rejected-binding-stopped", hotkey.clone());

    let mut initial_settings = engine.settings();
    initial_settings.sounds = !initial_settings.sounds;
    engine
        .update_settings(initial_settings.clone())
        .expect("save a first settings file while the shortcut is stopped");
    assert_eq!(engine.diagnostics().hotkey, HotkeyState::NotStarted);

    let wanted = HotkeyBinding::parse("Option+Space").expect("valid binding");
    assert_ne!(initial_settings.hotkey, wanted);
    let mut rejected = initial_settings.clone();
    rejected.hotkey = wanted.clone();

    *hotkey.reject_validate.lock().unwrap() = Some(InflectError::Deliver(
        "this keyboard cannot use that key as a shortcut".to_owned(),
    ));
    let err = engine
        .update_settings(rejected.clone())
        .expect_err("a binding the listener rejects must not be accepted while stopped");
    assert!(matches!(err, InflectError::Deliver(_)));
    assert_eq!(
        engine.settings(),
        initial_settings,
        "in-memory settings must not change when the listener rejects the binding"
    );
    assert_eq!(
        SettingsStore::new(paths.settings_path())
            .load()
            .expect("load settings from disk"),
        initial_settings,
        "settings on disk must keep the previous binding when the listener rejects the new one"
    );
    assert_eq!(engine.diagnostics().hotkey, HotkeyState::NotStarted);

    *hotkey.reject_validate.lock().unwrap() = None;
    engine
        .update_settings(rejected.clone())
        .expect("the same binding saves once the listener accepts it");
    assert_eq!(engine.settings(), rejected);
    assert_eq!(
        SettingsStore::new(paths.settings_path())
            .load()
            .expect("load updated settings"),
        rejected
    );
    assert_eq!(engine.diagnostics().hotkey, HotkeyState::NotStarted);

    engine.start().expect("start with the accepted binding");
    assert_eq!(hotkey.active_binding(), Some(wanted));

    engine.shutdown().expect("shutdown");
    let _ = fs::remove_dir_all(paths.root());
}
