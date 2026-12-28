//! While the user writes on Buddy's card, the shortcut that talks to Buddy dictates into that field.
//! Alone in its file, because where the keyboard is counts for the whole process.

#[path = "../src/bin/sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{DataPaths, HistoryStatus, HotkeyEventKind, ModeId, ModelId, Settings};
use inflect_engine::{Engine, IN_OWN_FIELD};
use rust_engine::LogMode;
use stage::{Ear, Stage};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[test]
fn talking_to_buddy_in_its_own_field_is_a_dictation() {
    let folder = std::env::temp_dir().join(format!("onset-own-field-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let stage = Stage::new();
    let engine = Engine::with_adapters_and_log_mode(DataPaths::from_root(&folder), stage.adapters(), LogMode::File).unwrap();
    engine.set_observer(Some(Arc::new(Ear(stage.clone()))));
    engine.start().unwrap();
    let mut settings = Settings {
        speech_model: Some(ModelId::new("cohere-nano")),
        mode: ModeId::professional(),
        ..engine.settings()
    };
    settings.helper.talk = true;
    engine.update_settings(settings).unwrap();
    let settle = || {
        let from = Instant::now();
        loop {
            let before = stage.state().moves;
            let _ = engine.status();
            std::thread::sleep(Duration::from_millis(80));
            if stage.state().moves == before {
                return;
            }
            assert!(from.elapsed() < Duration::from_secs(20), "the engine does not come to rest");
        }
    };
    settle();
    let mut now = 1_000;
    for (turn, (is_own, words)) in [(true, "also run the harbour tests"), (false, "when does the station open")].into_iter().enumerate() {
        IN_OWN_FIELD.store(is_own, Ordering::SeqCst);
        now += 700;
        stage.press(HotkeyEventKind::TalkDown, now);
        // Right Command alone counts after it was held for a moment.
        std::thread::sleep(Duration::from_millis(260));
        settle();
        let loudness = 0.2 + 0.004 * (1 + turn) as f32;
        let sound = (0..16_000).map(|i| (i as f32 / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * loudness);
        stage.set(|s| {
            s.said.push((loudness, words.to_owned()));
            s.chunks.push_back(sound.collect());
        });
        settle();
        now += 700;
        stage.press(HotkeyEventKind::Up, now);
        settle();
    }
    let kept: Vec<_> = engine.history().unwrap().into_iter().map(|it| (it.raw_text, it.status)).collect();
    assert_eq!(kept, [("also run the harbour tests".to_owned(), HistoryStatus::Delivered)]);
    let seen = |what: &str, word: &str| stage.state().seen.get(what).is_some_and(|all| all.iter().any(|it| it.contains(word)));
    assert!(seen("paste", "harbour") && !seen("paste", "station"), "only the dictation is pasted");
    let told: Vec<_> = stage.state().seen["told"].iter().filter(|it| it.starts_with("talk")).cloned().collect();
    assert!(told.iter().any(|it| it.contains("station")) && !told.iter().any(|it| it.contains("harbour")), "{told:?}");
    stage.end();
    engine.shutdown().unwrap();
    let _ = std::fs::remove_dir_all(&folder);
}
