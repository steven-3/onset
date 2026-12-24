use inflect_core::{
    Activation, AppContext, AppStyles, HistoryEntry, HistoryId, HistoryPolicy, HistoryStatus,
    InflectError, Mode, ModeId, ModeKind, ModelId, PolishBackend, ProviderConfig, ProviderId,
    ProviderKind, SecretRef, Settings, Timings, UpdateChannel, UpdateSettings, VocabEntry, VocabId,
    VocabSource, WarmPolicy,
};
use inflect_engine::{HistoryQuery, HistoryStore, SettingsStore, VocabStore};
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "inflect-stores-{label}-{}-{nanos}-{seq}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn sample_entry(
    id: &str,
    created_at: u64,
    raw: &str,
    final_text: &str,
    mode: &str,
) -> HistoryEntry {
    HistoryEntry {
        id: HistoryId::new(id),
        created_at,
        raw_text: raw.to_owned(),
        final_text: final_text.to_owned(),
        mode: ModeId::new(mode),
        model: ModelId::new("cohere-nano"),
        app: Some(AppContext {
            bundle_id: Some("com.example.Editor".to_owned()),
            app_name: "CodeEditor".to_owned(),
            window_title: Some("README.md".to_owned()),
            is_secure_field: false,
            secret: None,
            page: None,
        }),
        audio_ms: 1_200,
        timings: Timings {
            key_down_to_first_sample_ms: Some(20),
            stt_ms: Some(80),
            polish_ms: Some(5),
            deliver_ms: Some(12),
            release_to_insert_ms: Some(97),
        },
        status: HistoryStatus::Delivered,
        sensitive: false,
        blocked_by: None,
        style: None,
        rewrite: None,
        made: None,
    }
}

#[test]
fn missing_store_files_load_defaults_without_creating_files() {
    let dir = temp_dir("missing");
    let settings_path = dir.join("nested").join("settings.json");
    let vocab_path = dir.join("nested").join("vocab.json");
    let history_path = dir.join("nested").join("history.jsonl");

    let settings = SettingsStore::new(&settings_path)
        .load()
        .expect("missing settings should load default");
    assert_eq!(settings, Settings::default());
    assert!(!settings_path.exists());

    let vocab = VocabStore::new(&vocab_path)
        .list()
        .expect("missing vocab should load empty");
    assert!(vocab.is_empty());
    assert!(!vocab_path.exists());

    let history = HistoryStore::new(&history_path)
        .migrating_from(dir.join("nested").join("history.json"))
        .list(&HistoryPolicy::default())
        .expect("missing history should load empty");
    assert!(history.is_empty());
    assert!(!history_path.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_store_atomic_write_roundtrip_and_schema_version() {
    let dir = temp_dir("settings-rt");
    let path = dir.join("sub").join("settings.json");
    let store = SettingsStore::new(&path);

    let mut settings = Settings {
        activation: Activation::Toggle,
        speech_model: Some(ModelId::new("whisper-tiny")),
        llm_timeout_ms: 1_750,
        ..Settings::default()
    };
    settings.modes.push(Mode {
        id: ModeId::new("slack"),
        name: "Slack".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Keep it brief.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::new("openai")),
    });
    settings.providers.push(ProviderConfig {
        id: ProviderId::new("openai"),
        name: "OpenAI".to_owned(),
        kind: ProviderKind::OpenAiCompatible {
            base_url: "https://api.openai.com/v1".to_owned(),
            model: "gpt-4o-mini".to_owned(),
            key: Some(SecretRef::new("provider:openai")),
        },
    });

    store.save(&settings).expect("save settings");
    let raw = fs::read_to_string(&path).expect("read raw settings json");
    assert!(raw.contains('\n'), "settings json must be human-readable");
    let parsed: Value = serde_json::from_str(&raw).expect("valid json");
    assert_eq!(parsed["schema_version"], 10);

    // Ensure no leftover temp files remain in the parent directory.
    let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["settings.json"]);

    let loaded = store.load().expect("reload settings");
    assert_eq!(loaded, settings);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn history_keeps_every_dictation_unless_the_user_sets_a_limit() {
    assert_eq!(Settings::default().history.max_entries, None);

    let dir = temp_dir("settings-history-cap-migration");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    // Up to version 2 every file carried the old cap of 1,000. No screen ever offered it.
    fs::write(
        &path,
        r#"{ "schema_version": 2, "history": { "enabled": true, "max_entries": 1000, "retention_days": 30 } }"#,
    )
    .expect("write version 2 settings");
    let loaded = store.load().expect("load version 2 settings");
    assert_eq!(loaded.history.max_entries, None);
    assert_eq!(loaded.history.retention_days, Some(30));
    assert!(loaded.history.enabled);

    // Another cap was set on purpose, and a cap set after the change is kept.
    fs::write(
        &path,
        r#"{ "schema_version": 2, "history": { "enabled": true, "max_entries": 250 } }"#,
    )
    .expect("write version 2 settings with a chosen cap");
    assert_eq!(store.load().unwrap().history.max_entries, Some(250));
    let mut chosen = Settings::default();
    chosen.history.max_entries = Some(1_000);
    store.save(&chosen).expect("save chosen cap");
    assert_eq!(store.load().unwrap().history.max_entries, Some(1_000));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_saved_before_casual_replaced_raw_move_from_raw_to_casual() {
    let dir = temp_dir("settings-raw-to-casual");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    // Version 3 listed Raw first. Raw selected moves to Casual; the custom mode and every other
    // setting stay as saved.
    fs::write(
        &path,
        r#"{ "schema_version": 3, "mode": "raw", "llm_timeout_ms": 1750, "smart_formatting": true,
            "modes": [
              { "id": "raw", "name": "Raw", "kind": "Raw", "polish": "Rules" },
              { "id": "clean", "name": "Clean", "kind": "Clean", "polish": { "Llm": "local" } },
              { "id": "professional", "name": "Professional", "kind": "Professional", "polish": { "Llm": "local" } },
              { "id": "meeting", "name": "Meeting notes", "kind": { "Custom": { "instructions": "Action items." } }, "polish": { "Llm": "local" } }
            ] }"#,
    )
    .expect("write version 3 settings");
    let loaded = store.load().expect("load version 3 settings");
    assert_eq!(loaded.mode, ModeId::casual());
    let ids: Vec<&str> = loaded.modes.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        ["casual", "clean", "professional", "meeting", "prompt"]
    );
    assert_eq!(loaded.modes[0], Mode::casual());
    assert_eq!(
        loaded.modes[1].polish,
        PolishBackend::Llm(ProviderId::local())
    );
    assert_eq!(
        loaded.modes[3].kind,
        ModeKind::Custom {
            instructions: "Action items.".to_owned()
        }
    );
    assert_eq!(loaded.llm_timeout_ms, 1_750);
    assert!(loaded.smart_formatting);

    // Another mode selected stays selected, and a list without Raw still gets Casual first.
    fs::write(
        &path,
        r#"{ "schema_version": 3, "mode": "professional",
            "modes": [
              { "id": "clean", "name": "Clean", "kind": "Clean", "polish": "Rules" },
              { "id": "professional", "name": "Professional", "kind": "Professional", "polish": { "Llm": "local" } }
            ] }"#,
    )
    .expect("write version 3 settings without Raw");
    let loaded = store.load().expect("load version 3 settings without Raw");
    assert_eq!(loaded.mode, ModeId::professional());
    let ids: Vec<&str> = loaded.modes.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["casual", "clean", "professional", "prompt"]);

    // Raw chosen after the change, as `inflect config set mode raw` does, is kept.
    let chosen = Settings {
        mode: ModeId::raw(),
        ..Settings::default()
    };
    store.save(&chosen).expect("save Raw chosen");
    assert_eq!(store.load().unwrap(), chosen);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn moving_raw_to_casual_keeps_a_custom_mode_that_holds_casual() {
    let dir = temp_dir("settings-custom-casual");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    let use_bullets = Mode {
        id: ModeId::casual(),
        name: "Casual".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Use bullets.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::local()),
    };

    // A custom mode holds "casual" and the built-in Raw is selected. The custom mode stays as
    // saved, the built-in Casual joins first under the next free id, and Raw selected becomes
    // the built-in Casual.
    fs::write(
        &path,
        r#"{ "schema_version": 3, "mode": "raw",
            "modes": [
              { "id": "raw", "name": "Raw", "kind": "Raw", "polish": "Rules" },
              { "id": "clean", "name": "Clean", "kind": "Clean", "polish": "Rules" },
              { "id": "professional", "name": "Professional", "kind": "Professional", "polish": { "Llm": "local" } },
              { "id": "casual", "name": "Casual", "kind": { "Custom": { "instructions": "Use bullets." } }, "polish": { "Llm": "local" } }
            ] }"#,
    )
    .expect("write settings with a custom casual");
    let loaded = store.load().expect("load settings with a custom casual");
    let casual = Mode {
        id: ModeId::new("casual-2"),
        ..Mode::casual()
    };
    assert_eq!(
        loaded.modes,
        [
            casual.clone(),
            Mode::clean(),
            Mode::professional(),
            use_bullets.clone(),
            Mode::prompt(),
        ]
    );
    assert_eq!(loaded.mode, casual.id);
    assert_eq!(loaded.find_mode(&loaded.mode), Some(casual));
    assert_eq!(loaded.find_mode(&ModeId::casual()), Some(use_bullets));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn moving_raw_to_casual_keeps_a_selected_custom_mode_that_holds_raw() {
    let dir = temp_dir("settings-custom-raw");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    // A custom mode holds "raw" and is selected: it stays, and stays selected.
    fs::write(
        &path,
        r#"{ "schema_version": 3, "mode": "raw",
            "modes": [
              { "id": "clean", "name": "Clean", "kind": "Clean", "polish": "Rules" },
              { "id": "professional", "name": "Professional", "kind": "Professional", "polish": { "Llm": "local" } },
              { "id": "raw", "name": "Archive", "kind": { "Custom": { "instructions": "Keep it all." } }, "polish": { "Llm": "local" } }
            ] }"#,
    )
    .expect("write settings with a custom raw");
    let loaded = store.load().expect("load settings with a custom raw");
    let archive = Mode {
        id: ModeId::raw(),
        name: "Archive".to_owned(),
        kind: ModeKind::Custom {
            instructions: "Keep it all.".to_owned(),
        },
        polish: PolishBackend::Llm(ProviderId::local()),
    };
    assert_eq!(
        loaded.modes,
        [
            Mode::casual(),
            Mode::clean(),
            Mode::professional(),
            archive.clone(),
            Mode::prompt(),
        ]
    );
    assert_eq!(loaded.mode, ModeId::raw());
    assert_eq!(loaded.find_mode(&loaded.mode), Some(archive));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn version_four_adds_prompt_once_without_replacing_a_selected_custom_mode_or_opt_out() {
    let dir = temp_dir("settings-prompt");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    fs::write(
        &path,
        r#"{ "schema_version": 4, "mode": "prompt", "app_styles": {"enabled":false},
            "modes": [
              { "id": "prompt", "name": "My prompt", "kind": { "Custom": { "instructions": "Keep it short." } }, "polish": "Rules" },
              { "id": "clean", "name": "Clean", "kind": "Clean", "polish": "Rules" }
            ] }"#,
    )
    .unwrap();
    let loaded = store.load().unwrap();
    assert!(!loaded.app_styles.enabled);
    assert_eq!(loaded.mode, ModeId::prompt());
    assert_eq!(
        loaded.modes,
        [
            Mode {
                id: ModeId::prompt(),
                name: "My prompt".to_owned(),
                kind: ModeKind::Custom {
                    instructions: "Keep it short.".to_owned()
                },
                polish: PolishBackend::Rules,
            },
            Mode::clean(),
            Mode {
                id: ModeId::new("prompt-2"),
                ..Mode::prompt()
            },
        ]
    );
    store.save(&loaded).unwrap();
    assert_eq!(store.load().unwrap(), loaded);

    fs::write(
        &path,
        r#"{ "schema_version": 4, "mode": "raw", "modes": [
              { "id": "ask", "name": "Prompt", "kind": "Prompt", "polish": "Rules" }
            ] }"#,
    )
    .unwrap();
    let loaded = store.load().unwrap();
    assert!(loaded.app_styles.enabled);
    assert_eq!(loaded.mode, ModeId::raw());
    assert_eq!(loaded.modes.len(), 1);
    assert_eq!(loaded.modes[0].id, ModeId::new("ask"));
    assert_eq!(loaded.modes[0].polish, PolishBackend::Rules);
    let _ = fs::remove_dir_all(&dir);
}

/// 300 seconds was what every install started with, so nobody chose it. Any other time stays.
#[test]
fn the_old_start_value_for_idle_models_becomes_automatic() {
    let dir = temp_dir("settings-warm");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    for (file, want) in [
        (
            r#"{ "schema_version": 6, "warm": { "unload_after_idle_secs": 300, "preroll_ms": 0 } }"#,
            Some(WarmPolicy::AUTOMATIC),
        ),
        (r#"{ "schema_version": 6 }"#, Some(WarmPolicy::AUTOMATIC)),
        (
            r#"{ "schema_version": 6, "warm": { "unload_after_idle_secs": 60, "preroll_ms": 0 } }"#,
            Some(60),
        ),
        (
            r#"{ "schema_version": 6, "warm": { "unload_after_idle_secs": null, "preroll_ms": 0 } }"#,
            None,
        ),
        (
            r#"{ "schema_version": 7, "warm": { "unload_after_idle_secs": 300, "preroll_ms": 0 } }"#,
            Some(WarmPolicy::AUTOMATIC),
        ),
        (
            r#"{ "schema_version": 7, "warm": { "unload_after_idle_secs": 600, "preroll_ms": 0 } }"#,
            Some(600),
        ),
        (
            r#"{ "schema_version": 8, "warm": { "unload_after_idle_secs": 300, "preroll_ms": 0 } }"#,
            Some(300),
        ),
    ] {
        fs::write(&path, file).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.warm.unload_after_idle_secs, want, "{file}");
        store.save(&loaded).unwrap();
        assert_eq!(store.load().unwrap(), loaded, "{file}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A file from before the setting has no language, which is this computer's, and loses nothing.
/// Version 8 may hold a chosen one, or none.
#[test]
fn a_file_without_a_language_keeps_everything_and_a_chosen_one_stays() {
    let dir = temp_dir("settings-language");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    assert_eq!(store.load().unwrap().spoken_language, None);

    for version in [6, 7, 8] {
        for (language, want) in [("", None), (r#""spoken_language": "de","#, Some("de"))] {
            let file = format!(
                r#"{{ "schema_version": {version}, {language} "mode": "professional",
                    "live_words": true, "speech_model": "whisper-tiny",
                    "warm": {{ "unload_after_idle_secs": 60, "preroll_ms": 0 }} }}"#
            );
            fs::write(&path, &file).unwrap();
            let loaded = store.load().unwrap();
            let expected = Settings {
                mode: ModeId::professional(),
                live_words: true,
                speech_model: Some(ModelId::new("whisper-tiny")),
                spoken_language: want.map(str::to_owned),
                warm: WarmPolicy {
                    unload_after_idle_secs: Some(60),
                    preroll_ms: 0,
                },
                ..Settings::default()
            };
            assert_eq!(loaded, expected, "{file}");
            store.save(&loaded).unwrap();
            assert_eq!(store.load().unwrap(), loaded, "{file}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Every step since version 6 in one file: any of these versions may be on a user's disk, and what
/// they chose since must survive the next ones.
#[test]
fn versions_seven_to_nine_each_change_one_value_and_lose_nothing() {
    let dir = temp_dir("settings-seven-eight");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    let fresh = store.load().unwrap();
    assert_eq!(fresh, Settings::default());
    assert!(fresh.smart_formatting && fresh.live_words && fresh.read_screen);
    assert_eq!(
        fresh.warm.unload_after_idle_secs,
        Some(WarmPolicy::AUTOMATIC)
    );

    let file = |version: u32| {
        format!(
            r#"{{ "schema_version": {version}, "mode": "casual", "mode_for_other_apps": "professional",
                 "smart_formatting": false, "live_words": false, "read_screen": false,
                 "sounds": false, "app_styles": {{ "enabled": false }},
                 "warm": {{ "unload_after_idle_secs": 300, "preroll_ms": 40 }} }}"#
        )
    };
    for (version, smart_formatting, idle, live_words) in [
        (6, true, WarmPolicy::AUTOMATIC, true),
        (7, false, WarmPolicy::AUTOMATIC, true),
        (8, false, 300, true),
        (9, false, 300, false),
    ] {
        fs::write(&path, file(version)).unwrap();
        let loaded = store.load().unwrap();
        let want = Settings {
            mode: ModeId::casual(),
            mode_for_other_apps: Some(ModeId::professional()),
            smart_formatting,
            live_words,
            read_screen: false,
            sounds: false,
            app_styles: AppStyles {
                enabled: false,
                ..AppStyles::default()
            },
            warm: WarmPolicy {
                unload_after_idle_secs: Some(idle),
                preroll_ms: 40,
            },
            ..Settings::default()
        };
        assert_eq!(loaded, want, "from version {version}");
        store.save(&loaded).unwrap();
        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .contains("\"schema_version\": 10")
        );
        assert_eq!(store.load().unwrap(), loaded, "after version {version}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// A choice that is no old start value comes through from every version there was, and from a file
/// without one.
#[test]
fn what_the_user_chose_survives_every_older_version() {
    let dir = temp_dir("settings-every-version");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    let versions = (1..=10).map(|v| format!(r#""schema_version": {v}, "#));
    for version in std::iter::once(String::new()).chain(versions) {
        let file = format!(
            r#"{{ {version}"mode": "professional", "sounds": false,
                 "learn_from_edits": false, "read_screen": false, "live_words": true,
                 "spoken_language": "de", "speech_model": "whisper-tiny",
                 "app_styles": {{ "enabled": false }},
                 "history": {{ "enabled": false, "retention_days": 7, "max_entries": 40 }},
                 "warm": {{ "unload_after_idle_secs": 60, "preroll_ms": 0 }} }}"#
        );
        fs::write(&path, &file).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded.mode, ModeId::professional(), "{file}");
        assert!(!loaded.sounds && !loaded.learn_from_edits && !loaded.read_screen);
        assert!(loaded.live_words && !loaded.app_styles.enabled && !loaded.history.enabled);
        assert_eq!(loaded.history.retention_days, Some(7), "{file}");
        assert_eq!(loaded.history.max_entries, Some(40), "{file}");
        assert_eq!(loaded.spoken_language.as_deref(), Some("de"), "{file}");
        assert_eq!(loaded.speech_model, Some(ModelId::new("whisper-tiny")));
        assert_eq!(loaded.warm.unload_after_idle_secs, Some(60), "{file}");
        store.save(&loaded).unwrap();
        assert_eq!(store.load().unwrap(), loaded, "{file}");
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn version_seven_turns_smart_formatting_on_once_and_keeps_it_off_after_that() {
    let dir = temp_dir("settings-smart-formatting");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    assert!(store.load().unwrap().smart_formatting);

    for older in [
        r#"{ "schema_version": 6, "smart_formatting": false }"#,
        r#"{ "schema_version": 6, "mode": "clean" }"#,
        r#"{ "smart_formatting": false }"#,
    ] {
        fs::write(&path, older).unwrap();
        assert!(store.load().unwrap().smart_formatting, "{older}");
    }

    let off = Settings {
        smart_formatting: false,
        ..store.load().unwrap()
    };
    store.save(&off).unwrap();
    assert!(!store.load().unwrap().smart_formatting);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn live_words_come_on_once_for_an_older_file_and_a_choice_made_since_is_kept() {
    let dir = temp_dir("settings-live-words");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    for older in [
        r#"{ "live_words": false }"#,
        r#"{ "schema_version": 5 }"#,
        r#"{ "schema_version": 6, "live_words": false }"#,
        r#"{ "schema_version": 6, "live_words": true }"#,
        r#"{ "schema_version": 8, "live_words": false }"#,
    ] {
        fs::write(&path, older).unwrap();
        assert!(store.load().unwrap().live_words, "{older}");
    }

    let mut settings = store.load().unwrap();
    settings.live_words = false;
    store.save(&settings).unwrap();
    assert!(!store.load().unwrap().live_words);
    let _ = fs::remove_dir_all(&dir);
}

/// Word rules write Prompt from version 10 on. Every older file names the built-in model there.
#[test]
fn an_older_file_gets_a_prompt_by_word_rules_once() {
    let dir = temp_dir("settings-prompt-rules");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    let writer = |settings: &Settings, id: &ModeId| settings.find_mode(id).unwrap().polish;
    let local = PolishBackend::Llm(ProviderId::local());
    let service = PolishBackend::Llm(ProviderId::new("openai"));
    let save_as = |version: u32, polish: &PolishBackend| {
        let mut settings = Settings::default();
        for mode in &mut settings.modes {
            if mode.kind == ModeKind::Prompt {
                mode.polish = polish.clone();
            }
        }
        store.save(&settings).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        let raw = raw.replace(
            "\"schema_version\": 10",
            &format!("\"schema_version\": {version}"),
        );
        fs::write(&path, raw).unwrap();
        store.load().unwrap()
    };
    let older = save_as(9, &local);
    assert_eq!(writer(&older, &ModeId::prompt()), PolishBackend::Rules);
    assert_eq!(writer(&older, &ModeId::professional()), local);
    // A connected service was somebody's choice, and so is the model picked since.
    assert_eq!(writer(&save_as(9, &service), &ModeId::prompt()), service);
    assert_eq!(writer(&save_as(10, &local), &ModeId::prompt()), local);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn version_five_loads_default_updates_and_version_six_preserves_chosen_updates() {
    let dir = temp_dir("settings-updates");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    // Schema 5 had no `updates` field: defaults apply (build's default channel, auto_check on).
    fs::write(&path, r#"{ "schema_version": 5, "mode": "clean" }"#).unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.updates, UpdateSettings::default());
    assert!(loaded.updates.auto_check);

    // Partial `updates` fills missing fields with defaults.
    fs::write(
        &path,
        r#"{ "schema_version": 6, "updates": { "channel": "nightly" } }"#,
    )
    .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.updates.channel, UpdateChannel::Nightly);
    assert!(loaded.updates.auto_check);

    // Explicit choices round-trip and future fields inside `updates` are tolerated.
    let chosen = Settings {
        updates: UpdateSettings {
            channel: UpdateChannel::Nightly,
            auto_check: false,
        },
        ..Settings::default()
    };
    store.save(&chosen).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["schema_version"], 10);
    assert_eq!(parsed["updates"]["channel"], "nightly");
    assert_eq!(parsed["updates"]["auto_check"], false);
    assert_eq!(store.load().unwrap(), chosen);

    fs::write(
        &path,
        r#"{ "schema_version": 99, "updates": { "channel": "nightly", "auto_check": false, "future_field": 1 } }"#,
    )
    .unwrap();
    let loaded = store.load().unwrap();
    assert_eq!(loaded.updates.channel, UpdateChannel::Nightly);
    assert!(!loaded.updates.auto_check);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_store_tolerates_unknown_fields_and_missing_fields_and_rejects_corrupt_json() {
    let dir = temp_dir("settings-compat");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    fs::write(
        &path,
        r#"{
  "schema_version": 99,
  "unknown_future_flag": true,
  "mode": "raw",
  "paste": {
    "paste_at_cursor": false,
    "future_paste_field": 42
  },
  "warm": {
    "unload_after_idle_secs": 120
  }
}"#,
    )
    .expect("write forward-compat json");

    let loaded = store.load().expect("load tolerant settings");
    assert_eq!(loaded.mode, ModeId::raw());
    assert!(!loaded.paste.paste_at_cursor);
    assert!(loaded.paste.restore_clipboard);
    assert_eq!(loaded.warm.unload_after_idle_secs, Some(120));
    assert_eq!(loaded.warm.preroll_ms, 0);
    assert_eq!(loaded.llm_timeout_ms, 2_500);

    fs::write(&path, "{ not valid json").expect("write corrupt json");
    let err = store.load().expect_err("corrupt json must fail");
    assert!(matches!(err, InflectError::Io(_)));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn settings_saved_with_the_old_microphone_default_stop_holding_the_microphone_open() {
    let dir = temp_dir("settings-preroll-migration");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);

    // Version 1 wrote the old default of 250 ms into every file, and the old History cap of
    // 1,000. No screen ever offered either. Both are reset.
    fs::write(
        &path,
        r#"{ "schema_version": 1, "warm": { "unload_after_idle_secs": 600, "preroll_ms": 250 },
            "history": { "enabled": true, "max_entries": 1000 } }"#,
    )
    .expect("write version 1 settings");
    let loaded = store.load().expect("load version 1 settings");
    assert_eq!(loaded.warm.preroll_ms, 0);
    assert_eq!(loaded.warm.unload_after_idle_secs, Some(600));
    assert_eq!(loaded.history.max_entries, None);

    // A value chosen after the change is kept.
    let mut chosen = loaded;
    chosen.warm.preroll_ms = 250;
    store.save(&chosen).expect("save chosen settings");
    let reloaded = store.load().expect("reload chosen settings");
    assert_eq!(reloaded.warm.preroll_ms, 250);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn vocab_store_roundtrip_unknown_fields_and_corrupt_json() {
    let dir = temp_dir("vocab");
    let path = dir.join("vocab.json");
    let store = VocabStore::new(&path);

    let entries = vec![VocabEntry {
        id: VocabId::new("v1"),
        term: "NoteSector".to_owned(),
        heard_as: vec!["note secret".to_owned(), "note speaker".to_owned()],
        source: VocabSource::Manual,
        enabled: true,
        hits: 3,
        in_names: Vec::new(),
    }];
    store.save(&entries).expect("save vocab");
    let raw = fs::read_to_string(&path).expect("read vocab json");
    let parsed: Value = serde_json::from_str(&raw).expect("valid vocab json");
    assert_eq!(parsed["schema_version"], 1);
    assert_eq!(store.list().expect("load vocab"), entries);

    fs::write(
        &path,
        r#"{
  "schema_version": 4,
  "extra_root": "ok",
  "entries": [
    {
      "id": "v2",
      "term": "Inflect",
      "heard_as": ["in flecked"],
      "source": "Learned",
      "enabled": true,
      "hits": 1,
      "extra_entry_field": [1, 2, 3]
    }
  ]
}"#,
    )
    .expect("write tolerant vocab json");
    let loaded = store.list().expect("load tolerant vocab");
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].term, "Inflect");

    fs::write(&path, "[").expect("write corrupt vocab");
    assert!(matches!(store.list(), Err(InflectError::Io(_))));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_learned_word_that_was_undone_stays_known_when_the_vocabulary_is_saved_again() {
    let dir = temp_dir("vocab-undone");
    let store = VocabStore::new(dir.join("vocab.json"));
    let entry = VocabEntry {
        id: VocabId::new("v1"),
        term: "Marc".to_owned(),
        heard_as: vec!["Mark".to_owned()],
        source: VocabSource::Learned,
        enabled: true,
        hits: 0,
        in_names: vec!["Mark".to_owned()],
    };
    store.save(std::slice::from_ref(&entry)).unwrap();
    assert_eq!(store.undone("Mark", "Marc"), 0);
    assert_eq!(store.list().unwrap(), std::slice::from_ref(&entry));

    store.save_undone(&[], "Mark", "Marc").unwrap();
    store.save(&[entry]).unwrap();
    store.save_undone(&[], "Mark", "Marc").unwrap();
    assert_eq!(store.undone("Mark", "Marc"), 2);
    assert_eq!(store.undone("Katelyn", "Kaitlyn"), 0);
    let _ = fs::remove_dir_all(&dir);
}

/// Earlier versions stored `learn_from_corrections`, off for everybody, and did nothing with it.
#[test]
fn the_switch_nobody_could_see_does_not_turn_learning_off() {
    let dir = temp_dir("learn-setting");
    let path = dir.join("settings.json");
    let store = SettingsStore::new(&path);
    fs::write(
        &path,
        r#"{"schema_version": 1, "learn_from_corrections": false}"#,
    )
    .unwrap();
    let mut settings = store.load().unwrap();
    assert!(settings.learn_from_edits);
    settings.learn_from_edits = false;
    store.save(&settings).unwrap();
    assert!(!store.load().unwrap().learn_from_edits);
    let _ = fs::remove_dir_all(&dir);
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap()
}

const DAY_MS: u64 = 86_400_000;

fn unlimited() -> HistoryPolicy {
    HistoryPolicy {
        enabled: true,
        max_entries: None,
        retention_days: None,
    }
}

fn ids(entries: &[HistoryEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.id.as_str()).collect()
}

#[test]
fn history_store_query_search_delete_clear_pause_and_retention() {
    let dir = temp_dir("history");
    let path = dir.join("history.jsonl");
    let mut store = HistoryStore::new(&path);
    let now = now_ms();
    let all = unlimited();

    let old_entry = sample_entry(
        "h1",
        now - 10 * DAY_MS,
        "old note about cloud",
        "Old note about Claude.",
        "clean",
    );
    let mid_entry = sample_entry(
        "h2",
        now - 2 * DAY_MS,
        "ship the release",
        "Ship the release.",
        "raw",
    );
    let new_entry = sample_entry(
        "h3",
        now - 1_000,
        "open note sector dashboard",
        "Open NoteSector dashboard.",
        "professional",
    );
    for entry in [&old_entry, &mid_entry, &new_entry] {
        assert!(store.append(entry, &all).unwrap());
    }

    // One header line with the schema version, then one entry per line, oldest first.
    let raw = fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = raw.lines().collect();
    assert_eq!(lines.len(), 4);
    let header: Value = serde_json::from_str(lines[0]).expect("header is json");
    assert_eq!(header["schema_version"], 2);
    let first: Value = serde_json::from_str(lines[1]).expect("entry is json");
    assert_eq!(first["id"], "h1");
    assert_eq!(first["status"], "delivered");

    assert_eq!(ids(&store.list(&all).unwrap()), ["h3", "h2", "h1"]);

    // Search is case-insensitive and matches raw, final, or app name.
    let search = |store: &HistoryStore, text: &str| {
        store
            .query(
                &HistoryQuery {
                    search: Some(text.to_owned()),
                    ..Default::default()
                },
                &all,
            )
            .unwrap()
    };
    assert_eq!(ids(&search(&store, "notesector")), ["h3"]);
    assert_eq!(ids(&search(&store, "CLOUD")), ["h1"]);
    assert_eq!(search(&store, "codeeditor").len(), 3);
    assert!(search(&store, "nowhere").is_empty());

    // Mode filter and pages.
    let raw_only = store
        .query(
            &HistoryQuery {
                mode: Some(ModeId::raw()),
                ..Default::default()
            },
            &all,
        )
        .unwrap();
    assert_eq!(ids(&raw_only), ["h2"]);
    let page = |limit, offset| {
        store
            .query(
                &HistoryQuery {
                    limit: Some(limit),
                    offset: Some(offset),
                    ..Default::default()
                },
                &all,
            )
            .unwrap()
    };
    assert_eq!(ids(&page(1, 1)), ["h2"]);
    assert_eq!(ids(&page(2, 0)), ["h3", "h2"]);
    assert_eq!(ids(&page(5, 2)), ["h1"]);
    assert!(page(0, 0).is_empty());
    assert!(page(5, 3).is_empty());

    // History off leaves existing entries intact and ignores new ones.
    let paused = HistoryPolicy {
        enabled: false,
        ..all
    };
    let skipped = sample_entry("h4", now, "ignored", "Ignored.", "clean");
    assert!(!store.append(&skipped, &paused).unwrap());
    assert_eq!(store.list(&all).unwrap().len(), 3);

    // Retention hides what is past the window or over the cap at once, and applying the policy
    // removes it from the file.
    let strict = HistoryPolicy {
        enabled: true,
        max_entries: Some(2),
        retention_days: Some(5),
    };
    let newest = sample_entry("h5", now, "latest entry", "Latest entry.", "clean");
    assert!(store.append(&newest, &all).unwrap());
    assert_eq!(ids(&store.list(&strict).unwrap()), ["h5", "h3"]);
    assert_eq!(store.list(&all).unwrap().len(), 4);
    assert_eq!(store.apply_policy(&strict, now).unwrap().removed, 2);
    assert_eq!(ids(&store.list(&all).unwrap()), ["h5", "h3"]);
    let raw = fs::read_to_string(&path).unwrap();
    assert!(!raw.contains("old note about cloud") && !raw.contains("ship the release"));

    // Get by id, delete one entry, and clear all.
    assert_eq!(
        store
            .get(&HistoryId::new("h3"), &all)
            .unwrap()
            .unwrap()
            .final_text,
        "Open NoteSector dashboard."
    );
    assert!(store.get(&HistoryId::new("h1"), &all).unwrap().is_none());
    assert!(store.delete(&HistoryId::new("h3")).unwrap());
    assert!(!store.delete(&HistoryId::new("missing")).unwrap());
    assert_eq!(ids(&store.list(&all).unwrap()), ["h5"]);
    assert!(store.get(&HistoryId::new("h3"), &all).unwrap().is_none());

    store.clear().unwrap();
    assert!(store.list(&all).unwrap().is_empty());
    assert!(store.append(&new_entry, &all).unwrap());
    assert_eq!(ids(&store.list(&all).unwrap()), ["h3"]);

    // Lines it cannot read are skipped, unknown fields ignored, and an entry saved before the
    // status existed reads as delivered.
    fs::write(
        &path,
        concat!(
            r#"{"schema_version":2}"#,
            "\n",
            r#"{"id":"hx","created_at":1000,"raw_text":"hi","final_text":"Hi.","mode":"clean","model":"m1","app":null,"audio_ms":500,"timings":{"stt_ms":12,"unknown_timing":99},"unknown_entry_field":"ignore-me"}"#,
            "\n",
            "{broken\n",
        ),
    )
    .unwrap();
    let compat = store.list(&all).unwrap();
    assert_eq!(ids(&compat), ["hx"]);
    assert_eq!(compat[0].status, HistoryStatus::Delivered);
    // Nothing can show or delete the unreadable line, so its words go at the next tidy.
    assert_eq!(store.apply_policy(&all, now_ms()).unwrap().removed, 1);
    assert!(!fs::read_to_string(&path).unwrap().contains("broken"));
    assert_eq!(ids(&store.list(&all).unwrap()), ["hx"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn history_saved_by_older_builds_moves_to_the_new_file_without_loss() {
    let dir = temp_dir("history-migration");
    let legacy = dir.join("history.json");
    let path = dir.join("history.jsonl");
    let now = now_ms();
    // Older builds wrote one document, newest first, and no status.
    let mut entries = Vec::new();
    for i in 0..300u64 {
        let mut entry = serde_json::to_value(sample_entry(
            &format!("old-{i}"),
            now - (300 - i) * 60_000,
            &format!("raw words {i}"),
            &format!("Words {i}."),
            "clean",
        ))
        .unwrap();
        entry.as_object_mut().unwrap().remove("status");
        entries.push(entry);
    }
    entries.reverse();
    let doc = serde_json::json!({ "schema_version": 1, "entries": entries });
    fs::write(&legacy, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();

    let mut store = HistoryStore::new(&path).migrating_from(&legacy);
    let all = unlimited();
    let listed = store.list(&all).unwrap();
    assert_eq!(listed.len(), 300);
    assert_eq!(listed[0].id.as_str(), "old-299");
    assert_eq!(listed[299].id.as_str(), "old-0");
    assert_eq!(listed[150].final_text, "Words 149.");
    assert!(listed.iter().all(|e| e.status == HistoryStatus::Delivered));
    assert!(
        !legacy.exists(),
        "the old file goes once its entries are moved"
    );

    let newest = sample_entry("new", now, "fresh words", "Fresh words.", "clean");
    assert!(store.append(&newest, &all).unwrap());
    let reopened = HistoryStore::new(&path).migrating_from(&legacy);
    let listed = reopened.list(&all).unwrap();
    assert_eq!(listed.len(), 301);
    assert_eq!(listed[0].id.as_str(), "new");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn deleting_a_dictation_removes_its_words_from_the_file() {
    let dir = temp_dir("history-delete");
    let path = dir.join("history.jsonl");
    let mut store = HistoryStore::new(&path);
    let all = unlimited();
    let now = now_ms();
    for (id, words) in [
        ("a", "first words"),
        ("b", "private words"),
        ("c", "last words"),
    ] {
        let entry = sample_entry(id, now, words, words, "clean");
        store.append(&entry, &all).unwrap();
    }

    assert!(store.delete(&HistoryId::new("b")).unwrap());
    assert!(!fs::read_to_string(&path).unwrap().contains("private"));
    assert_eq!(ids(&store.list(&all).unwrap()), ["c", "a"]);

    let entry = sample_entry("d", now, "more words", "More words.", "clean");
    store.append(&entry, &all).unwrap();
    assert_eq!(ids(&store.list(&all).unwrap()), ["d", "c", "a"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_crash_while_saving_loses_at_most_the_entry_being_written() {
    let dir = temp_dir("history-torn");
    let path = dir.join("history.jsonl");
    let mut store = HistoryStore::new(&path);
    let all = unlimited();
    let now = now_ms();
    store
        .append(&sample_entry("a", now, "one", "One.", "clean"), &all)
        .unwrap();
    store
        .append(&sample_entry("b", now, "two", "Two.", "clean"), &all)
        .unwrap();
    // The machine lost power part way through writing a third line.
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    file.write_all(br#"{"id":"c","created_at":17,"raw_text":"half said"#)
        .unwrap();
    drop(file);

    assert_eq!(ids(&store.list(&all).unwrap()), ["b", "a"]);
    store
        .append(&sample_entry("d", now, "four", "Four.", "clean"), &all)
        .unwrap();
    assert_eq!(ids(&store.list(&all).unwrap()), ["d", "b", "a"]);
    // The fragment was never saved, and its words go the next time History is tidied.
    assert_eq!(store.apply_policy(&all, now).unwrap().removed, 1);
    assert!(!fs::read_to_string(&path).unwrap().contains("half said"));
    assert_eq!(ids(&store.list(&all).unwrap()), ["d", "b", "a"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_history_cap_takes_what_it_pushed_out_off_the_disk() {
    let dir = temp_dir("history-cap");
    let path = dir.join("history.jsonl");
    let mut store = HistoryStore::new(&path);
    let now = now_ms();
    let capped = HistoryPolicy {
        enabled: true,
        max_entries: Some(40),
        retention_days: None,
    };
    for i in 0..400 {
        let words = format!("words number {i:03}");
        let entry = sample_entry(&format!("e{i}"), now, &words, &words, "clean");
        store.append(&entry, &capped).unwrap();
        // What the engine does after every save under a cap.
        store.apply_policy(&capped, now).unwrap();
        let listed = store.list(&capped).unwrap();
        assert_eq!(listed.len(), (i + 1).min(40));
        assert_eq!(listed[0].id.as_str(), format!("e{i}"));
        let text = fs::read_to_string(&path).unwrap();
        if i >= 40 {
            let gone = format!("words number {:03}", i - 40);
            assert!(!text.contains(&gone), "{gone} is still on disk");
        }
    }
    // Lines left blank are written out of the file now and then, so it does not keep growing.
    let len = fs::metadata(&path).unwrap().len();
    assert!(
        len < 160 * 1024,
        "the file grew to {len} bytes for 40 entries"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn files_that_hold_dictated_text_are_readable_only_by_their_owner() {
    use std::os::unix::fs::PermissionsExt;

    // The default data folder sits inside the user's private Library. INFLECT_HOME can point
    // anywhere, so the files cannot lean on their folder for privacy.
    let dir = temp_dir("private-files");
    let mut history = HistoryStore::new(dir.join("history.jsonl"));
    history
        .append(
            &sample_entry("h1", 1_000, "raw words", "Final words.", "clean"),
            &HistoryPolicy::default(),
        )
        .unwrap();
    let vocab = VocabStore::new(dir.join("vocab.json"));
    vocab.save(&[]).unwrap();
    let settings = SettingsStore::new(dir.join("settings.json"));
    settings.save(&Settings::default()).unwrap();

    for name in ["history.jsonl", "vocab.json", "settings.json"] {
        let mode = fs::metadata(dir.join(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{name} is mode {mode:o}");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// Every file in `dir`, hidden ones included, whose bytes contain `words`.
fn files_holding(dir: &std::path::Path, words: &str) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .filter(|e| {
            fs::read(e.path())
                .unwrap()
                .windows(words.len())
                .any(|w| w == words.as_bytes())
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// An older build's `history.json` with one entry per id, newest first, without `status`.
fn write_legacy(path: &std::path::Path, entries: &[HistoryEntry]) {
    let entries: Vec<Value> = entries
        .iter()
        .rev()
        .map(|e| {
            let mut value = serde_json::to_value(e).unwrap();
            value.as_object_mut().unwrap().remove("status");
            value
        })
        .collect();
    let doc = serde_json::json!({ "schema_version": 1, "entries": entries });
    fs::write(path, serde_json::to_vec_pretty(&doc).unwrap()).unwrap();
}

#[test]
fn a_move_interrupted_before_the_old_file_went_finishes_without_duplicates_or_leftover_words() {
    let dir = temp_dir("history-move-interrupted");
    let legacy = dir.join("history.json");
    let path = dir.join("history.jsonl");
    let now = now_ms();
    let old = [
        sample_entry(
            "old-1",
            now - 2_000,
            "first old words",
            "First old words.",
            "clean",
        ),
        sample_entry(
            "old-2",
            now - 1_000,
            "secret old words",
            "Secret old words.",
            "clean",
        ),
    ];
    write_legacy(&legacy, &old);
    // The move wrote the new file, then the process died before it removed the old one.
    let store = HistoryStore::new(&path).migrating_from(&legacy);
    store.list(&unlimited()).unwrap();
    write_legacy(&legacy, &old);
    assert!(legacy.exists() && path.exists());

    let mut store = HistoryStore::new(&path).migrating_from(&legacy);
    assert_eq!(ids(&store.list(&unlimited()).unwrap()), ["old-2", "old-1"]);
    assert!(store.delete(&HistoryId::new("old-2")).unwrap());
    assert_eq!(ids(&store.list(&unlimited()).unwrap()), ["old-1"]);
    assert!(files_holding(&dir, "secret old words").is_empty());
    assert!(!legacy.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_leaves_no_words_in_any_file_a_crash_left_behind() {
    let dir = temp_dir("history-clear-leftovers");
    let legacy = dir.join("history.json");
    let path = dir.join("history.jsonl");
    let now = now_ms();
    let mut store = HistoryStore::new(&path).migrating_from(&legacy);
    store
        .append(
            &sample_entry("a", now, "kept words", "Kept words.", "clean"),
            &unlimited(),
        )
        .unwrap();
    // A rewrite of this build, and a save of an older build, both died before their rename.
    fs::write(
        dir.join(".history.jsonl.tmp.4242.0"),
        "kept words in a rewrite",
    )
    .unwrap();
    fs::write(
        dir.join(".history.json.tmp.4242.1"),
        "kept words in an old save",
    )
    .unwrap();
    fs::write(&legacy, "kept words in a file that never moved").unwrap();

    store.clear().unwrap();
    assert!(store.list(&unlimited()).unwrap().is_empty());
    assert_eq!(files_holding(&dir, "kept words"), Vec::<String>::new());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_unreadable_old_history_file_is_set_aside_and_saving_goes_on() {
    let dir = temp_dir("history-legacy-malformed");
    let legacy = dir.join("history.json");
    let path = dir.join("history.jsonl");
    fs::write(&legacy, "{ \"entries\": [ { \"id\": \"half written words").unwrap();
    let now = now_ms();

    let mut store = HistoryStore::new(&path).migrating_from(&legacy);
    let entry = sample_entry("new", now, "new words", "New words.", "clean");
    assert!(store.append(&entry, &unlimited()).unwrap());
    assert_eq!(ids(&store.list(&unlimited()).unwrap()), ["new"]);
    assert!(!legacy.exists());
    // Kept for the user to recover, until they clear History.
    assert_eq!(files_holding(&dir, "half written words").len(), 1);
    store.clear().unwrap();
    assert!(files_holding(&dir, "half written words").is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_history_file_that_was_readable_by_others_becomes_private_on_the_next_save() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("history-widened");
    let path = dir.join("history.jsonl");
    let now = now_ms();
    let mut store = HistoryStore::new(&path);
    store
        .append(&sample_entry("a", now, "a", "A.", "clean"), &unlimited())
        .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    store
        .append(&sample_entry("b", now, "b", "B.", "clean"), &unlimited())
        .unwrap();
    let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "history.jsonl is mode {mode:o}");

    let _ = fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn a_save_that_fails_is_reported_and_the_next_one_still_works() {
    use std::os::unix::fs::PermissionsExt;

    let dir = temp_dir("history-read-only");
    let path = dir.join("history.jsonl");
    let now = now_ms();
    let mut store = HistoryStore::new(&path);
    store
        .append(&sample_entry("a", now, "a", "A.", "clean"), &unlimited())
        .unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    let refused = sample_entry("b", now, "b", "B.", "clean");
    assert!(matches!(
        store.append(&refused, &unlimited()),
        Err(InflectError::Io(_))
    ));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    store
        .append(&sample_entry("c", now, "c", "C.", "clean"), &unlimited())
        .unwrap();
    assert_eq!(ids(&store.list(&unlimited()).unwrap()), ["c", "a"]);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pages_read_with_a_cursor_hold_every_entry_once_in_order() {
    let dir = temp_dir("history-cursor");
    let mut store = HistoryStore::new(dir.join("history.jsonl"));
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap();
    for i in 0..25u64 {
        let words = if i % 3 == 0 {
            "about the budget"
        } else {
            "about lunch"
        };
        let entry = sample_entry(&format!("e{i}"), now + i, words, words, "clean");
        assert!(store.append(&entry, &unlimited()).unwrap());
    }

    let read_all = |search: Option<&str>| {
        let mut seen = Vec::new();
        let mut before = None;
        loop {
            let query = HistoryQuery {
                search: search.map(str::to_owned),
                limit: Some(4),
                before: before.clone(),
                ..HistoryQuery::default()
            };
            let page = store.query(&query, &unlimited()).unwrap();
            let Some(last) = page.last() else { break };
            before = Some(last.id.clone());
            seen.extend(page.iter().map(|e| e.id.as_str().to_owned()));
        }
        seen
    };
    let newest_first = |keep: fn(u64) -> bool| -> Vec<String> {
        (0..25u64)
            .rev()
            .filter(|i| keep(*i))
            .map(|i| format!("e{i}"))
            .collect()
    };
    assert_eq!(read_all(None), newest_first(|_| true));
    assert_eq!(read_all(Some("budget")), newest_first(|i| i % 3 == 0));

    // A cursor whose entry is gone finds nothing older. The app then reads from the start.
    assert!(store.delete(&HistoryId::new("e10")).unwrap());
    let past_deleted = HistoryQuery {
        before: Some(HistoryId::new("e10")),
        ..HistoryQuery::default()
    };
    assert!(store.query(&past_deleted, &unlimited()).unwrap().is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn search_finds_words_whatever_characters_they_hold_and_counts_hidden_entries_under_a_cap() {
    let dir = temp_dir("search-chars");
    let path = dir.join("history.jsonl");
    let mut store = HistoryStore::new(&path);
    let words = [
        ("q", r#"she said "ship it" twice"#),
        ("b", r"save to C:\notes\today"),
        ("n", "first line\nsecond line"),
        ("e", "ÉTÉ À PARIS"),
        ("k", "a 5 \u{212A} rise"),
        ("s", "ΟΔΟΣ"),
        ("p", "plain words"),
    ];
    for (i, (id, text)) in words.iter().enumerate() {
        let entry = sample_entry(id, 1_000 + i as u64, text, text, "clean");
        assert!(store.append(&entry, &unlimited()).unwrap());
    }
    // A line from a newer build: it has an id and a time, but this build cannot read it whole.
    let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
    writeln!(
        file,
        r#"{{"id":"future","created_at":2000,"raw_text":"plain words","status":{{"Archived":1}}}}"#
    )
    .unwrap();
    drop(file);

    let search = |text: &str, policy: &HistoryPolicy, before: Option<&str>| -> Vec<String> {
        let query = HistoryQuery {
            search: Some(text.to_owned()),
            before: before.map(HistoryId::new),
            ..HistoryQuery::default()
        };
        let found = store.query(&query, policy).unwrap();
        found.iter().map(|e| e.id.as_str().to_owned()).collect()
    };
    let all = unlimited();
    assert_eq!(search(r#""ship it""#, &all, None), ["q"]);
    assert_eq!(search(r"c:\notes", &all, None), ["b"]);
    assert_eq!(search("line\nsecond", &all, None), ["n"]);
    assert_eq!(search("été à", &all, None), ["e"]);
    assert_eq!(search("5 k", &all, None), ["k"]);
    assert_eq!(search("οδος", &all, None), ["s"]);
    assert_eq!(search("PLAIN", &all, None), ["p"]);
    // The cursor is found even though it does not match the search.
    assert_eq!(search("line", &all, Some("e")), ["n"]);

    // The unreadable newer line and the six newest entries fill a cap of seven, so "q", the
    // oldest, is hidden whether or not a line matches the search.
    let capped = HistoryPolicy {
        enabled: true,
        max_entries: Some(7),
        retention_days: None,
    };
    assert!(search("ship", &capped, None).is_empty());
    assert_eq!(search("save", &capped, None), ["b"]);
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn delete_removes_one_dictation_when_two_old_entries_share_its_id() {
    // Builds before ids were unique could give two dictations, saved by two processes in the
    // same millisecond, the same id.
    let dir = temp_dir("shared-id");
    let mut store = HistoryStore::new(dir.join("history.jsonl"));
    let first = sample_entry("hist-1-1", 1_000, "first", "First.", "clean");
    let second = sample_entry("hist-1-1", 1_001, "second", "Second.", "clean");
    assert!(store.append(&first, &unlimited()).unwrap());
    assert!(store.append(&second, &unlimited()).unwrap());

    assert!(store.delete(&HistoryId::new("hist-1-1")).unwrap());
    let left = store.list(&unlimited()).unwrap();
    assert_eq!(
        left.len(),
        1,
        "one Delete removed {} dictations",
        2 - left.len()
    );
    assert!(store.delete(&HistoryId::new("hist-1-1")).unwrap());
    assert!(store.list(&unlimited()).unwrap().is_empty());
    let _ = fs::remove_dir_all(&dir);
}
