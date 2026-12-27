//! A ChatGPT plan in the engine: signed in to, used for a dictation, and disconnected.

// Shared with `diagnostics_and_logging.rs`, which uses all of it.
#[allow(dead_code)]
mod diagnostics_fakes;
#[path = "../../inflect-llm/tests/common/openai.rs"]
mod openai;

use diagnostics_fakes::{
    FakeAudio, FakeFrontApp, FakeHotkey, FakeInjector, FakePermissions, FakeStt, RecordingObserver,
    TestModels, now_epoch_ms, speech_samples, temp_paths,
};
use inflect_core::{
    DataPaths, DeliveryOutcome, HotkeyEventKind, HotkeyTapKind, LlmProvider, ModeId,
    PermissionKind, PermissionState, PolishBackend, ProviderConfig, ProviderId, ProviderKind,
    Result, SecretRef, SecretStore, WarmPolicy,
};
use inflect_engine::{
    ChatGptEndpoints, ChatGptState, ConnectionVerdict, Engine, EngineAdapters, LlmProviderFactory,
    LogMode,
};
use openai::{OpenAi, browse, query};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
struct Secrets(Arc<Mutex<HashMap<String, String>>>);

impl SecretStore for Secrets {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(key.as_str()).cloned())
    }
    fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        let (key, secret) = (key.as_str().to_owned(), secret.to_owned());
        self.0.lock().unwrap().insert(key, secret);
        Ok(())
    }
    fn delete(&self, key: &SecretRef) -> Result<()> {
        self.0.lock().unwrap().remove(key.as_str());
        Ok(())
    }
}

/// Builds nothing: only the endpoints count.
struct Factory(ChatGptEndpoints);

impl LlmProviderFactory for Factory {
    fn build(
        &self,
        _: &ProviderConfig,
        _: &dyn SecretStore,
        _: WarmPolicy,
    ) -> Result<Arc<dyn LlmProvider>> {
        panic!("the plan does not come from here")
    }
    fn test_connection(
        &self,
        _: &ProviderConfig,
        _: &dyn SecretStore,
        _: Duration,
    ) -> ConnectionVerdict {
        panic!("the plan does not come from here")
    }
    fn chatgpt_endpoints(&self) -> ChatGptEndpoints {
        self.0.clone()
    }
}

struct Setup {
    openai: OpenAi,
    engine: Engine,
    paths: DataPaths,
    secrets: Secrets,
    audio: FakeAudio,
    hotkey: FakeHotkey,
    observer: Arc<RecordingObserver>,
}

fn setup(name: &str) -> Setup {
    let openai = OpenAi::start();
    let paths = temp_paths(name);
    let permissions = FakePermissions::new();
    permissions.set(PermissionKind::Accessibility, PermissionState::Granted);
    let (audio, hotkey) = (FakeAudio::new(), FakeHotkey::new(HotkeyTapKind::Active));
    let secrets = Secrets::default();
    let adapters = EngineAdapters {
        audio: Box::new(audio.clone()),
        stt: Box::new(FakeStt::ok(
            "um we should ship the banana release on friday",
        )),
        hotkey: Box::new(hotkey.clone()),
        injector: Box::new(FakeInjector::new(Ok(DeliveryOutcome::Pasted))),
        permissions: Box::new(permissions),
        front_app: Box::new(FakeFrontApp),
        secrets: Box::new(secrets.clone()),
        llm_factory: Arc::new(Factory(openai.endpoints())),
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
    Setup {
        openai,
        engine,
        paths,
        secrets,
        audio,
        hotkey,
        observer,
    }
}

impl Setup {
    fn state(&self) -> ChatGptState {
        self.engine.chatgpt_status().expect("status").state
    }

    fn sign_in(&self) {
        let page = self.engine.start_chatgpt_sign_in(false).expect("start");
        assert_eq!(self.state(), ChatGptState::WaitingForBrowser);
        self.openai.agree(&page);
        assert_eq!(self.state(), ChatGptState::Connected { plan_use: true });
    }

    fn providers(&self) -> Vec<ProviderConfig> {
        self.engine.settings().providers
    }

    /// Picks the plan for a mode and has every app written in it.
    fn use_for(&self, id: &str) {
        let mut settings = self.engine.settings();
        settings.mode = ModeId::new(id);
        settings.app_styles.enabled = false;
        for mode in &mut settings.modes {
            if mode.id.as_str() == id {
                mode.polish = PolishBackend::Llm(ProviderId::new("chatgpt"));
            }
        }
        self.engine.update_settings(settings).expect("settings");
    }
}

#[test]
fn a_plan_that_was_signed_in_to_writes_a_dictation() {
    let setup = setup("chatgpt-dictation");
    assert_eq!(setup.state(), ChatGptState::SignedOut);
    assert!(setup.providers().is_empty());
    setup.sign_in();
    let providers = setup.providers();
    assert_eq!(providers.len(), 1);
    assert!(
        matches!(&providers[0].kind, ProviderKind::ChatGpt { model, .. } if model == "gpt-6-luna")
    );
    let verdict = setup.engine.test_provider(&providers[0].id).expect("test");
    assert_eq!(verdict, ConnectionVerdict::Works);

    setup.use_for("professional");
    let answer = "We should ship the banana release on Friday.";
    setup
        .openai
        .answer("/v1/responses", [openai::completed(&[answer])]);
    setup.engine.start().expect("start");
    setup.audio.push(speech_samples(4_000));
    setup.hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
    thread::sleep(Duration::from_millis(80));
    setup.hotkey.emit(HotkeyEventKind::Up, now_epoch_ms());
    let entry = setup.observer.wait_finished();
    assert_eq!(entry.final_text, answer);

    // Everything Onset wrote: settings, History, the log.
    setup.engine.shutdown().expect("shutdown");
    let mut read = 0;
    for file in std::fs::read_dir(setup.paths.root()).expect("folder") {
        let path = file.expect("file").path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            read += 1;
            for private in [
                "access-secret",
                "refresh-secret",
                "eyJ",
                "person@example.com",
            ] {
                assert!(!text.contains(private), "{private} in {}", path.display());
            }
        }
    }
    assert!(read > 0);
}

#[test]
fn key_down_opens_the_connection_only_for_a_mode_that_uses_the_plan() {
    let setup = setup("chatgpt-key-down");
    setup.sign_in();
    setup.engine.start().expect("start");
    let dictate = || {
        setup.audio.push(speech_samples(4_000));
        setup.hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
        thread::sleep(Duration::from_millis(150));
        setup.hotkey.emit(HotkeyEventKind::Cancel, now_epoch_ms());
        let _ = setup.engine.diagnostics();
    };
    let opened = || setup.openai.requests("/v1/models").len();
    dictate();
    assert_eq!(opened(), 0);

    setup.use_for("professional");
    dictate();
    let deadline = Instant::now() + Duration::from_secs(5);
    while opened() == 0 {
        assert!(Instant::now() < deadline, "no connection was opened");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(setup.openai.requests("/v1/responses").is_empty());
}

/// The apps' own styles are written by rules, so only the setting names the plan.
#[test]
fn key_down_opens_the_connection_when_the_plan_fixes_slips() {
    let setup = setup("chatgpt-key-down-slips");
    setup.sign_in();
    let mut settings = setup.engine.settings();
    settings.fix_slips = Some(ProviderId::new("chatgpt"));
    setup.engine.update_settings(settings).expect("settings");
    setup.engine.start().expect("start");
    setup.audio.push(speech_samples(4_000));
    setup.hotkey.emit(HotkeyEventKind::Down, now_epoch_ms());
    let deadline = Instant::now() + Duration::from_secs(5);
    while setup.openai.requests("/v1/models").is_empty() {
        assert!(Instant::now() < deadline, "no connection was opened");
        thread::sleep(Duration::from_millis(10));
    }
    setup.hotkey.emit(HotkeyEventKind::Cancel, now_epoch_ms());
    assert!(setup.openai.requests("/v1/responses").is_empty());
}

#[test]
fn disconnecting_takes_the_plan_out_of_the_modes_and_leaves_no_token() {
    for removes_the_provider in [false, true] {
        let setup = setup("chatgpt-disconnect");
        setup.sign_in();
        setup.use_for("professional");
        if removes_the_provider {
            let id = ProviderId::new("chatgpt");
            setup.engine.delete_provider(&id).expect("delete");
        } else {
            assert!(setup.engine.disconnect_chatgpt().expect("disconnect"));
        }
        let kept = || setup.secrets.0.lock().unwrap()["provider.chatgpt"].clone();
        let deadline = Instant::now() + Duration::from_secs(5);
        while kept().contains("secret-") {
            assert!(Instant::now() < deadline, "the tokens are still there");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(setup.providers().is_empty());
        assert_eq!(setup.state(), ChatGptState::SignedOut);
        assert_eq!(setup.openai.requests("/revoke").len(), 1);
        let modes = setup.engine.settings().modes;
        assert!(modes.iter().all(
            |mode| !matches!(&mode.polish, PolishBackend::Llm(id) if id.as_str() == "chatgpt")
        ));
    }
}

#[test]
fn the_engine_answers_while_the_browser_is_open() {
    let setup = setup("chatgpt-waiting");
    let page = setup.engine.start_chatgpt_sign_in(false).expect("start");
    let started = Instant::now();
    let _ = setup.engine.settings();
    assert!(started.elapsed() < Duration::from_secs(1));

    setup.engine.cancel_chatgpt_sign_in().expect("cancel");
    assert_eq!(setup.state(), ChatGptState::SignedOut);

    // Declined: nothing is added.
    let page = {
        drop(page);
        setup.engine.start_chatgpt_sign_in(false).expect("again")
    };
    let asked = query(&page);
    browse(&format!(
        "{}?error=access_denied&state={}",
        asked["redirect_uri"], asked["state"]
    ));
    assert!(setup.providers().is_empty());
    assert!(
        setup
            .engine
            .chatgpt_status()
            .expect("status")
            .problem
            .is_some()
    );
}
