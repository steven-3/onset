//! The live chat with Buddy, which only the Blood engine has: a double tap of the talk shortcut, then one question for
//! each thing that is said, until it ends. The microphone and the recognizer are made up.

#[path = "../src/bin/sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{DataPaths, HotkeyBinding, HotkeyEventKind, InflectError, ModelId, Settings};
use inflect_engine::{Engine, SECOND_TAP};
use rust_engine::LogMode;
use stage::{Ear, Outcome, Stage};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const BEGINS: &str = "<the chat begins>";
const ENDS: &str = "<the chat ends>";
const BREAKS_OFF: &str = "<the chat breaks off>";

struct Room {
    stage: Stage,
    engine: Engine,
    now: u64,
    turn: u32,
    folder: PathBuf,
}

fn rest(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn tone(ms: usize, loudness: f32) -> Vec<f32> {
    (0..16 * ms).map(|i| (i as f32 / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * loudness).collect()
}

impl Room {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let number = NEXT.fetch_add(1, Ordering::SeqCst);
        let folder = std::env::temp_dir().join(format!("onset-chat-{}-{number}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let stage = Stage::new();
        let engine =
            Engine::with_adapters_and_log_mode(DataPaths::from_root(&folder), stage.adapters(), LogMode::File).unwrap();
        engine.set_observer(Some(Arc::new(Ear(stage.clone()))));
        engine.start().unwrap();
        let mut settings = Settings { speech_model: Some(ModelId::new("cohere-nano")), ..engine.settings() };
        settings.helper.talk = true;
        engine.update_settings(settings).unwrap();
        let room = Self { stage, engine, now: 1_000_000, turn: 0, folder };
        room.settle();
        room
    }

    /// Waits until the engine has nothing left to do.
    fn settle(&self) {
        let from = Instant::now();
        loop {
            let before = self.stage.state().moves;
            let _ = self.engine.status();
            rest(90);
            if self.stage.state().moves == before {
                return;
            }
            assert!(from.elapsed() < Duration::from_secs(20), "the engine does not come to rest");
        }
    }

    fn key(&mut self, kind: HotkeyEventKind, after_ms: u64) {
        self.now += after_ms;
        self.stage.press(kind, self.now);
    }

    fn second_down(&mut self, after_ms: u64) {
        self.now += after_ms;
        self.stage.press(HotkeyEventKind::TalkDown, self.now | SECOND_TAP);
    }

    fn tap(&mut self) {
        self.key(HotkeyEventKind::TalkDown, 5_000);
        rest(40);
        self.key(HotkeyEventKind::Up, 80);
    }

    fn double_tap(&mut self) {
        self.tap();
        rest(40);
        self.second_down(120);
        rest(40);
        self.key(HotkeyEventKind::Up, 80);
    }

    fn chat() -> Self {
        let mut room = Self::new();
        room.double_tap();
        room.settle();
        assert_eq!(room.told(), [BEGINS]);
        assert!(room.hears());
        room
    }

    /// Sound that the recognizer reads as `words`, and quiet after it.
    fn say(&mut self, words: &str, quiet_ms: usize) {
        self.turn += 1;
        let loudness = 0.2 + 0.004 * self.turn as f32;
        self.stage.set(|s| {
            s.said.push((loudness, words.to_owned()));
            s.chunks.push_back(tone(900, loudness));
            s.chunks.push_back(vec![0.0; 16 * quiet_ms]);
        });
    }

    /// What Buddy was told.
    fn told(&self) -> Vec<String> {
        let state = self.stage.state();
        let all = state.seen.get("told").into_iter().flatten();
        all.filter_map(|it| it.strip_prefix("talk \"")).map(|it| it.trim_end_matches('"').to_owned()).collect()
    }

    fn microphone(&self) -> Vec<String> {
        let state = self.stage.state();
        let all = state.seen.get("microphone").into_iter().flatten();
        all.filter(|it| it.starts_with("start") || *it == "stop").map(|it| it[..4].to_owned()).collect()
    }

    fn hears(&self) -> bool {
        self.microphone().last().is_some_and(|it| it == "star")
    }

    fn errors(&self) -> Vec<String> {
        self.stage.state().seen["told"].iter().filter(|it| it.starts_with("error")).cloned().collect()
    }

    /// No word of `said` is in History, in the log or in any other file.
    fn end(self, said: &[&str]) {
        assert!(self.engine.history().unwrap().is_empty(), "History has something of a chat");
        self.stage.end();
        self.engine.shutdown().unwrap();
        let mut folders = vec![self.folder.clone()];
        let mut files = 0;
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                    continue;
                }
                files += 1;
                let kept = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
                for words in said {
                    assert!(!kept.contains(words), "{} has {words:?}", path.display());
                }
            }
        }
        assert!(files > 1, "nothing was looked at");
        std::fs::remove_dir_all(&self.folder).unwrap();
    }
}

#[test]
fn only_two_short_presses_open_a_chat() {
    let mut room = Room::new();
    // A tap, and a tap with a letter after it, as in a copy.
    room.tap();
    rest(260);
    room.key(HotkeyEventKind::TalkDown, 900);
    rest(40);
    room.key(HotkeyEventKind::Cancel, 60);
    room.second_down(900);
    rest(40);
    room.key(HotkeyEventKind::Cancel, 60);
    rest(260);
    room.settle();
    assert!(room.microphone().is_empty() && room.told().is_empty(), "{:?} {:?}", room.microphone(), room.told());
    // Held, it is one question, also right after a tap.
    for is_after_a_tap in [false, true] {
        if is_after_a_tap {
            room.tap();
            room.second_down(120);
        } else {
            room.key(HotkeyEventKind::TalkDown, 5_000);
        }
        rest(260);
        room.settle();
        assert!(room.hears());
        room.say("How far is the moon", 0);
        room.settle();
        room.key(HotkeyEventKind::Up, 1_500);
        room.settle();
        assert!(!room.hears());
    }
    assert_eq!(room.told(), ["How far is the moon", "How far is the moon"]);
    // The first tap opens no microphone. The release of the second one does.
    let before = room.microphone().len();
    room.tap();
    rest(40);
    room.second_down(120);
    rest(60);
    assert_eq!(room.microphone().len(), before);
    room.key(HotkeyEventKind::Up, 80);
    room.settle();
    assert_eq!(room.microphone().len(), before + 1);
    assert_eq!(room.told().last().unwrap(), BEGINS);
    room.end(&["the moon"]);
}

#[test]
fn a_shortcut_with_a_key_opens_a_chat_too() {
    let mut room = Room::new();
    let mut settings = room.engine.settings();
    settings.helper.talk_shortcut = HotkeyBinding::parse("Control+Space").unwrap();
    room.engine.update_settings(settings).unwrap();
    room.settle();
    // As with every such shortcut the first tap records at once. It is no question.
    room.tap();
    room.say("a stray word", 0);
    room.second_down(120);
    rest(40);
    room.key(HotkeyEventKind::Up, 80);
    room.settle();
    assert_eq!(room.told(), [BEGINS]);
    assert!(room.hears());
    room.say("What time is it", 1_200);
    room.settle();
    // Two taps end it, and the second one neither opens another nor asks anything.
    room.double_tap();
    room.settle();
    assert_eq!(room.told(), [BEGINS, "What time is it", ENDS]);
    assert!(!room.hears());
    room.end(&["a stray word", "What time is it"]);
}

#[test]
fn each_thing_said_is_a_question_of_its_own_and_in_order() {
    let mut room = Room::chat();
    room.say("How far is the moon", 1_200);
    room.settle();
    assert_eq!(room.told(), [BEGINS, "How far is the moon"]);
    // A pause to think is no end.
    room.say("And how far", 600);
    room.stage.set(|s| s.said.push((0.0, String::new())));
    room.settle();
    assert_eq!(room.told().len(), 2, "{:?}", room.told());
    room.stage.set(|s| s.chunks.push_back(vec![0.0; 16 * 600]));
    room.settle();
    assert_eq!(room.told().last().unwrap(), "And how far");
    // The recognizer is slow with the first of three.
    room.stage.set(|s| s.is_hearing_slow = true);
    for words in ["Red apples", "Green pears", "Blue plums"] {
        room.say(words, 1_200);
        rest(120);
    }
    room.stage.set(|s| s.is_hearing_slow = false);
    room.settle();
    assert_eq!(room.told()[3..], ["Red apples", "Green pears", "Blue plums"]);
    assert_eq!(room.microphone(), ["star"], "the microphone was closed between two questions");
    room.end(&["the moon", "And how far", "apples", "pears", "plums"]);
}

#[test]
fn quiet_noise_and_filler_are_no_questions() {
    let mut room = Room::chat();
    let mut seed = 7_u32;
    let mut noise = |ms: usize, loudness: f32| -> Vec<f32> {
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as f32 / 32_768.0 - 1.0
        };
        (0..16 * ms).map(|_| next() * loudness).collect()
    };
    let quiet = noise(40_000, 0.002);
    let knock = noise(60, 0.3);
    let after = noise(2_000, 0.002);
    room.stage.set(|s| {
        s.chunks.push_back(quiet);
        s.chunks.push_back(knock);
        s.chunks.push_back(after);
    });
    room.settle();
    assert!(!room.stage.state().seen["recognizer"].iter().any(|it| it.contains("samples as")), "noise was asked about");
    // A voice, but no words: a hum, a cough, and what a recognizer makes of them.
    for heard in ["", "um", "Uh, um.", "Thank you.", "Hmm", "…"] {
        room.say(heard, 1_200);
        room.settle();
    }
    assert_eq!(room.told(), [BEGINS]);
    room.say("um how far is the moon", 1_200);
    room.settle();
    assert_eq!(room.told().len(), 2);
    assert!(room.told()[1].ends_with("ow far is the moon"), "{:?}", room.told());
    room.end(&["the moon"]);
}

#[test]
fn every_end_closes_the_microphone() {
    type Act = fn(&mut Room);
    let ends: [(&str, Act, &str); 9] = [
        ("a tap", |r| r.tap(), ENDS),
        ("a double tap", Room::double_tap, ENDS),
        ("a dictation", |r| r.key(HotkeyEventKind::Down, 3_000), ENDS),
        ("the Stop button", |r| r.engine.end_dictation().unwrap(), ENDS),
        ("Escape", |r| r.key(HotkeyEventKind::Cancel, 3_000), BREAKS_OFF),
        ("the close button, a locked or sleeping Mac", |r| r.engine.cancel_dictation().unwrap(), BREAKS_OFF),
        ("a lost microphone", |r| r.stage.set(|s| s.mic_lost = true), BREAKS_OFF),
        ("the switch", |r| {
            let mut settings = r.engine.settings();
            settings.helper.talk = false;
            r.engine.update_settings(settings).unwrap();
        }, BREAKS_OFF),
        ("Pause", |r| r.engine.stop().unwrap(), BREAKS_OFF),
    ];
    let rooms = ends.map(|(what, act, end)| {
        std::thread::spawn(move || {
            let mut room = Room::chat();
            room.say("How far is the moon", 1_200);
            room.settle();
            act(&mut room);
            room.settle();
            assert_eq!(room.told(), [BEGINS, "How far is the moon", end], "{what}");
            let microphone = room.microphone();
            if what == "a dictation" {
                assert_eq!(microphone, ["star", "stop", "star"], "{what}");
                room.key(HotkeyEventKind::Cancel, 2_000);
                room.settle();
            } else {
                assert_eq!(microphone, ["star", "stop"], "{what}");
            }
            // Nobody listens any more.
            room.say("Nobody hears this", 1_200);
            room.settle();
            assert_eq!(room.told().len(), 3, "{what}");
            assert_eq!(room.errors().len(), usize::from(what == "a lost microphone"), "{what}: {:?}", room.errors());
            room.end(&["the moon", "Nobody hears"]);
        })
    });
    for room in rooms {
        room.join().unwrap();
    }
}

#[test]
fn the_last_words_count_when_the_user_is_done_and_not_when_they_give_up() {
    for (is_done, wanted) in [(true, vec![BEGINS, ENDS, "Call the bank"]), (false, vec![BEGINS, BREAKS_OFF])] {
        let mut room = Room::chat();
        // No pause after them yet.
        room.say("Call the bank", 100);
        rest(60);
        if is_done {
            room.tap();
        } else {
            room.key(HotkeyEventKind::Cancel, 3_000);
        }
        room.settle();
        assert_eq!(room.told(), wanted);
        room.end(&["the bank"]);
    }
}

#[test]
fn a_chat_leaves_dictation_as_it_is_and_typing_does_not_end_it() {
    let mut room = Room::chat();
    // Another key beside the shortcut of either kind types a character.
    room.key(HotkeyEventKind::TalkDown, 3_000);
    rest(40);
    room.key(HotkeyEventKind::Cancel, 60);
    room.settle();
    assert_eq!(room.told(), [BEGINS]);
    room.key(HotkeyEventKind::Down, 3_000);
    rest(40);
    room.key(HotkeyEventKind::Cancel, 90);
    room.settle();
    assert_eq!(room.told(), [BEGINS, ENDS, BEGINS]);
    assert!(room.hears());
    // Held, the talk shortcut changes nothing: he hears already.
    room.key(HotkeyEventKind::TalkDown, 3_000);
    rest(260);
    room.key(HotkeyEventKind::Up, 1_500);
    room.settle();
    assert_eq!(room.told().len(), 3);
    // Hold to talk starts at once and pastes.
    room.key(HotkeyEventKind::Down, 3_000);
    rest(60);
    assert_eq!(room.microphone().last().unwrap(), "star");
    room.settle();
    room.say("A letter to the harbour", 0);
    room.settle();
    room.key(HotkeyEventKind::Up, 2_000);
    room.settle();
    assert!(room.stage.state().seen["paste"].iter().any(|it| it.contains("harbour")));
    assert!(!room.told().iter().any(|it| it.contains("harbour")));
    let kept = room.engine.history().unwrap();
    assert_eq!(kept.iter().map(|it| it.raw_text.as_str()).collect::<Vec<_>>(), ["A letter to the harbour"]);
    room.engine.clear_history().unwrap();
    // While its words are on their way, a double tap waits for them.
    room.stage.set(|s| s.is_hearing_slow = true);
    room.key(HotkeyEventKind::Down, 3_000);
    room.settle();
    room.say("A second letter", 0);
    room.settle();
    room.key(HotkeyEventKind::Up, 2_000);
    rest(60);
    room.double_tap();
    rest(60);
    room.stage.set(|s| s.is_hearing_slow = false);
    room.settle();
    assert!(room.stage.state().seen["paste"].iter().any(|it| it.contains("A second letter")));
    assert_eq!(room.told().last().unwrap(), BEGINS);
    room.engine.clear_history().unwrap();
    room.end(&[]);
}

#[test]
fn words_survive_a_recognizer_that_dies_and_trouble_is_told() {
    let mut room = Room::chat();
    room.stage.set(|s| s.hears = Outcome::Dies);
    let loads = |room: &Room| room.stage.state().seen["recognizer"].iter().filter(|it| it.starts_with("load")).count();
    let before = loads(&room);
    room.say("How far is the moon", 1_200);
    let from = Instant::now();
    while loads(&room) == before && from.elapsed() < Duration::from_secs(5) {
        if room.stage.state().loaded.is_none() {
            room.stage.set(|s| s.hears = Outcome::Good);
        }
        rest(2);
    }
    room.settle();
    assert_eq!(room.told(), [BEGINS, "How far is the moon"]);
    // One that hears nothing any more ends the chat, and nothing is kept.
    room.stage.set(|s| s.hears = Outcome::Fails);
    room.say("And the sun", 1_200);
    room.settle();
    assert_eq!(room.told().last().unwrap(), BREAKS_OFF);
    assert!(!room.hears());
    let missed = format!("{:?}", InflectError::Stt(inflect_core::copy::ASK_NOT_HEARD.to_owned()));
    assert!(room.errors().last().unwrap().contains(&missed), "{:?}", room.errors());
    room.end(&["the moon", "the sun"]);
}

#[test]
fn a_trap_ends_the_chat_and_says_so() {
    for point in ["microphone is read", "words are heard"] {
        let mut room = Room::chat();
        room.stage.set(|s| s.trap = Some((point, 0)));
        room.say("How far is the moon", 1_200);
        room.settle();
        rest(300);
        room.settle();
        assert_eq!(room.told(), [BEGINS, BREAKS_OFF], "{point}");
        assert!(!room.hears(), "{point}: {:?}", room.microphone());
        // The next one works.
        room.stage.set(|s| s.trap = None);
        room.double_tap();
        room.settle();
        room.say("How far is the sun", 1_200);
        room.settle();
        assert_eq!(room.told()[2..], [BEGINS, "How far is the sun"], "{point}");
        room.end(&["the moon", "the sun"]);
    }
}

/// `CHAT_LIMIT` is a minute.
#[test]
fn a_chat_that_is_left_alone_ends_by_itself() {
    let mut room = Room::chat();
    rest(14_000);
    // Typing on the card starts the minute anew, and so do words.
    room.engine.chat_goes_on();
    rest(4_000);
    room.say("How far is the moon", 1_200);
    room.settle();
    let said = Instant::now();
    rest(3_000);
    // A hum does not.
    room.say("", 1_200);
    rest(53_000);
    assert!(room.hears(), "it ended too soon");
    while room.hears() && said.elapsed() < Duration::from_secs(70) {
        rest(50);
    }
    let took = said.elapsed();
    assert!(took > Duration::from_secs(58) && took < Duration::from_secs(63), "{took:?}");
    room.settle();
    assert_eq!(room.told(), [BEGINS, "How far is the moon", ENDS]);
    room.end(&["the moon"]);
}
