//! A trap in any part of the Blood engine loses no words, and the engine goes on. Something the
//! engine asks for panics here, which traps the errand that asked.

#[path = "../src/bin/sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{
    DataPaths, EngineStatus, HistoryStatus, HotkeyEventKind, ModeId, ModelId, Settings,
};
use inflect_engine::Engine;
use rust_engine::LogMode;
use stage::{Ear, Stage};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Run {
    stage: Stage,
    engine: Option<Engine>,
    folder: PathBuf,
    now: u64,
}

impl Run {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("onset-traps-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut run = Self { stage: Stage::new(), engine: None, folder, now: 1_000 };
        run.open();
        run
    }

    fn open(&mut self) {
        let paths = DataPaths::from_root(&self.folder);
        let engine = Engine::with_adapters_and_log_mode(paths, self.stage.adapters(), LogMode::File).unwrap();
        engine.set_observer(Some(Arc::new(Ear(self.stage.clone()))));
        engine.start().unwrap();
        let settings = Settings {
            speech_model: Some(ModelId::new("cohere-nano")),
            mode: ModeId::professional(),
            ..engine.settings()
        };
        engine.update_settings(settings).unwrap();
        self.engine = Some(engine);
        self.settle();
    }

    fn engine(&self) -> &Engine {
        self.engine.as_ref().unwrap()
    }

    fn settle(&self) {
        let from = Instant::now();
        loop {
            let before = self.stage.state().moves;
            let _ = self.engine().status();
            std::thread::sleep(Duration::from_millis(80));
            if self.stage.state().moves == before {
                return;
            }
            assert!(from.elapsed() < Duration::from_secs(20), "the engine does not come to rest");
        }
    }

    fn press(&mut self, kind: HotkeyEventKind) {
        self.now += 700;
        self.stage.press(kind, self.now);
        self.settle();
    }

    fn say(&mut self, text: &str) {
        let loudness = 0.2 + 0.004 * (1 + self.stage.state().said.len()) as f32;
        let sound = (0..16_000).map(|i| (i as f32 / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * loudness);
        self.stage.set(|s| {
            s.said.push((loudness, text.to_owned()));
            s.chunks.push_back(sound.collect());
        });
        self.settle();
    }

    fn dictate(&mut self, text: &str) {
        self.press(HotkeyEventKind::Down);
        self.say(text);
        self.press(HotkeyEventKind::Up);
    }

    /// What History holds of `words`, once nothing is on its way there.
    fn kept(&self, words: &str) -> Vec<HistoryStatus> {
        let until = Instant::now() + Duration::from_secs(4);
        loop {
            let all = self.engine().history().unwrap();
            let found: Vec<_> = all.into_iter().filter(|it| it.raw_text == words).map(|it| it.status).collect();
            if !found.is_empty() || Instant::now() > until {
                return found;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stage.end();
        if let Some(engine) = self.engine.take() {
            engine.shutdown().unwrap();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// Three dictations. In the second something panics at `point`, after it went well `times` times:
/// from the key press on, or once the words are said.
fn go_on_after(point: &'static str, times: u32, is_said: bool) {
    let before = inflect_engine::traps();
    let mut run = Run::new(&format!("{}-{times}", point.replace(' ', "-")));
    run.dictate("the first one goes well");
    let arm = |run: &Run| run.stage.set(|s| s.trap = Some((point, times)));
    if !is_said {
        arm(&run);
    }
    run.press(HotkeyEventKind::Down);
    run.say("the second one meets a trap");
    if is_said {
        arm(&run);
        run.settle();
    }
    run.press(HotkeyEventKind::Up);
    let is_over = run.stage.state().trap.is_none();
    run.stage.set(|s| s.trap = None);
    assert!(is_over && inflect_engine::traps() > before, "nothing trapped at {point:?} after {times}");
    let second = run.kept("the second one meets a trap");
    assert_eq!(second.len(), 1, "trap at {point:?} after {times}: History has {second:?}");
    assert_eq!(run.engine().status(), EngineStatus::Ready, "trap at {point:?} after {times}");
    run.dictate("the third one goes well again");
    assert_eq!(run.kept("the third one goes well again"), [HistoryStatus::Delivered], "after {point:?}, {times}");
    let pasted = run.stage.state().seen["paste"].iter().filter(|it| it.contains("hird one")).count();
    assert_eq!(pasted, 1, "after {point:?}, {times}");
}

macro_rules! traps {
    ($($name:ident: $point:literal, $times:expr, $is_said:literal;)*) => {
        $(#[test]
        fn $name() {
            for times in $times {
                go_on_after($point, times, $is_said);
            }
        })*
    };
}

traps! {
    while_the_microphone_is_read: "microphone is read", [2, 5], true;
    while_the_microphone_stops: "microphone stops", [0], false;
    while_sound_goes_to_the_recognizer: "sound is fed", [0], false;
    while_live_words_are_read: "live words are read", [0, 3], true;
    while_the_words_are_heard: "words are heard", [0], false;
    while_the_loop_checks_a_right: "the loop checks a right", [0], false;
    while_the_app_is_looked_at: "the app is looked at", [0, 1, 2], false;
    while_the_writer_writes: "the writer writes", [0], false;
    while_the_text_is_pasted: "the text is pasted", [0], false;
    while_the_status_is_told: "the status is told", [0, 1, 2, 3, 4], false;
    while_the_end_is_told: "the end is told", [0], false;
}

/// The loop itself traps before a word is said. The user hears at once that this dictation is over.
#[test]
fn while_the_stream_opens() {
    let mut run = Run::new("stream");
    run.stage.set(|s| s.trap = Some(("the stream opens", 0)));
    run.press(HotkeyEventKind::Down);
    assert!(run.stage.state().trap.is_none());
    assert_eq!(run.engine().status(), EngineStatus::Ready);
    assert!(run.stage.state().seen["told"].iter().any(|it| it.starts_with("error ")));
    run.press(HotkeyEventKind::Up);
    run.dictate("the next one goes well");
    assert_eq!(run.kept("the next one goes well"), [HistoryStatus::Delivered]);
}

/// What is said to Onset is kept nowhere, also after a trap in the loop or in the errand that hears it.
#[test]
fn a_trap_while_talking_to_onset_keeps_nothing() {
    let mut run = Run::new("talk");
    let mut settings = run.engine().settings();
    settings.helper.talk = true;
    run.engine().update_settings(settings).unwrap();
    for point in ["words are heard", "the loop checks a right"] {
        run.press(HotkeyEventKind::TalkDown);
        std::thread::sleep(Duration::from_millis(260));
        run.say("when does the harbour open");
        run.stage.set(|s| s.trap = Some((point, 0)));
        run.press(HotkeyEventKind::Up);
        run.engine().check_permission(inflect_core::PermissionKind::Microphone);
        run.settle();
        assert!(run.stage.state().trap.is_none(), "{point}");
    }
    run.dictate("a dictation goes well");
    assert_eq!(run.kept("a dictation goes well"), [HistoryStatus::Delivered]);
    assert_eq!(run.engine().history().unwrap().len(), 1);
    let log = std::fs::read_to_string(DataPaths::from_root(&run.folder).log_path()).unwrap();
    assert!(!log.contains("harbour"));
}

/// The same while it is still recorded.
#[test]
fn a_trap_while_onset_listens_keeps_nothing() {
    for point in ["microphone is read", "microphone stops", "the status is told"] {
        let before = inflect_engine::traps();
        let mut run = Run::new(&format!("talk-{}", point.replace(' ', "-")));
        let mut settings = run.engine().settings();
        settings.helper.talk = true;
        run.engine().update_settings(settings).unwrap();
        run.press(HotkeyEventKind::TalkDown);
        std::thread::sleep(Duration::from_millis(260));
        run.settle();
        run.say("when does the harbour open");
        run.stage.set(|s| s.trap = Some((point, 0)));
        run.settle();
        run.press(HotkeyEventKind::Up);
        run.stage.set(|s| s.trap = None);
        assert!(inflect_engine::traps() > before, "nothing trapped at {point:?}");
        run.dictate("a dictation after it");
        assert_eq!(run.kept("a dictation after it"), [HistoryStatus::Delivered], "after {point:?}");
        assert_eq!(run.engine().history().unwrap().len(), 1, "after {point:?}");
        let log = std::fs::read_to_string(DataPaths::from_root(&run.folder).log_path()).unwrap();
        assert!(!log.contains("harbour"), "after {point:?}");
        assert!(!run.stage.state().seen["paste"].iter().any(|it| it.contains("harbour")), "after {point:?}");
    }
}

/// The whole engine goes, right after the key came up. What was said is there after the next start.
#[test]
fn quitting_with_a_trap_on_the_way_keeps_the_words() {
    let mut run = Run::new("quit");
    run.press(HotkeyEventKind::Down);
    run.say("said just before the end");
    run.stage.set(|s| s.trap = Some(("words are heard", 0)));
    run.now += 700;
    run.stage.press(HotkeyEventKind::Up, run.now);
    std::thread::sleep(Duration::from_millis(5));
    run.engine.take().unwrap().shutdown().unwrap();
    run.open();
    assert_eq!(run.kept("said just before the end").len(), 1);
}
