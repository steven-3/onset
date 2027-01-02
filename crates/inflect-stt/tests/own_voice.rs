//! Only the user's words are written while somebody else talks in the room, with the real
//! recognizer and the real speaker model.
//!
//! Needs macOS voices, Cohere Transcribe 2 Nano in the models folder, and the path of
//! `Nemotron-3-Diarization-Q8_0.gguf` in `INFLECT_OWN_VOICE_MODEL`, so no check runs it by itself:
//! `cargo test -p inflect-stt --features native --test own_voice -- --ignored`. `INFLECT_STT_WORKER` names another helper to test than the one built with the test.
#![cfg(all(feature = "native", target_os = "macos"))]

use inflect_core::{SttEngine, SttOptions};
use inflect_stt::framing::DEFAULT_MAX_FRAME_BYTES;
use inflect_stt::native::{NativeBackend, NativeConfig, NativeSttEngine};
use inflect_stt::protocol::{Request, Response, read_response, write_request};
use std::io::{BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const MODEL_FILE: &str = "cohere-transcribe-2.0-nano-Q8_0.gguf";
const MS: usize = 16;
const USER: &str = "Samantha";
const OTHER: &str = "Daniel";

fn models() -> (PathBuf, PathBuf) {
    let dir = std::env::var_os("INFLECT_MODELS_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            // As scripts/models-dir.sh: Onset kept its models under its first name once.
            let support =
                PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
            ["Onset/models", "Inflect/models"]
                .map(|folder| support.join(folder))
                .into_iter()
                .find(|folder| folder.is_dir())
        })
        .expect("a models folder");
    let voices = std::env::var_os("INFLECT_OWN_VOICE_MODEL").expect("INFLECT_OWN_VOICE_MODEL");
    (dir.join(MODEL_FILE), PathBuf::from(voices))
}

/// `text` in a macOS voice at `level` dBFS.
fn say(voice: &str, text: &str, level: f32) -> Vec<f32> {
    // The tests run beside each other.
    static SAID: AtomicU32 = AtomicU32::new(0);
    let at = SAID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("own-voice-{}-{at}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("said.wav");
    let said = Command::new("say")
        .args(["-v", voice, "--data-format=LEI16@16000", "-o"])
        .arg(&path)
        .arg(text)
        .status()
        .unwrap();
    assert!(said.success(), "say with {voice}");
    let mut sound: Vec<f32> = hound::WavReader::open(&path)
        .unwrap()
        .samples::<i16>()
        .map(|s| f32::from(s.unwrap()) / 32_768.0)
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    let rms = (sound.iter().map(|s| s * s).sum::<f32>() / sound.len() as f32).sqrt();
    let gain = 10f32.powf(level / 20.0) / rms;
    sound.iter_mut().for_each(|s| *s *= gain);
    sound
}

fn engine(speech: &Path, voices: Option<PathBuf>) -> NativeSttEngine {
    engine_on(NativeBackend::Auto, speech, voices)
}

fn engine_on(backend: NativeBackend, speech: &Path, voices: Option<PathBuf>) -> NativeSttEngine {
    let own_voice = voices.is_some();
    let mut engine = NativeSttEngine::with_config(NativeConfig {
        backend,
        own_voice: voices,
        ..NativeConfig::default()
    });
    engine.load(speech).unwrap();
    for _ in 0..3_000 {
        if engine.hears_own_voice() == own_voice {
            return engine;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the speaker model did not load");
}

fn heard(engine: &mut NativeSttEngine, sound: &[f32]) -> String {
    let mut stream = engine.start_stream(&SttOptions::default()).unwrap();
    for part in sound.chunks(480) {
        stream.feed(part).unwrap();
    }
    let text = stream.finish().unwrap().text.to_lowercase();
    println!("{text}");
    text
}

/// Dictates twice with nobody else there, after which the engine knows how the user sounds.
fn tell_who_the_user_is(engine: &mut NativeSttEngine) {
    for text in [
        "The first draft of the plan is ready for everybody to read.",
        "We can look at the open questions together tomorrow morning.",
    ] {
        heard(engine, &say(USER, text, -26.0));
    }
    assert!(engine.learned_voice().is_some());
}

#[test]
#[ignore = "needs two models"]
fn somebody_across_the_room_is_not_written_down() {
    let (speech, voices) = models();
    let quiet = vec![0.0; 600 * MS];
    let first = say(
        USER,
        "Please move the meeting to Thursday afternoon.",
        -26.0,
    );
    let last = say(USER, "Then send everybody the new calendar entry.", -26.0);
    let other = "The kitchen window was open all night and the cat went out.";
    let with = |level: f32| {
        let other = say(OTHER, other, level);
        [&quiet[..], &first, &quiet, &other, &quiet, &last, &quiet].concat()
    };
    let alone = [&quiet[..], &first, &quiet, &last, &quiet].concat();
    let far = with(-42.0);
    let users = ["thursday", "afternoon", "then", "send", "calendar", "entry"];
    let others = ["kitchen", "window", "night", "cat"];

    let mut everybody = engine(&speech, None);
    let mut user = engine(&speech, Some(voices));
    // Nobody is left out before it is known who the user is.
    assert!(heard(&mut everybody, &far).contains("kitchen"));
    assert!(heard(&mut user, &far).contains("kitchen"));
    tell_who_the_user_is(&mut user);
    assert_eq!(heard(&mut user, &alone), heard(&mut everybody, &alone));

    let text = heard(&mut user, &far);
    for word in users {
        assert!(text.contains(word), "{word} is missing: {text}");
    }
    for word in others {
        assert!(!text.contains(word), "{word} got in: {text}");
    }

    // Beside each other at the microphone they take turns, and both are written down.
    let near = heard(&mut user, &with(-28.0));
    assert!(
        near.contains("kitchen") && near.contains("calendar"),
        "{near}"
    );

    // Somebody louder than the user, before, between and after what the user says.
    let louder = say(OTHER, other, -14.0);
    for parts in [
        [&louder[..], &first, &last],
        [&first, &louder, &last],
        [&first, &last, &louder],
    ] {
        let [a, b, c] = parts;
        let text = heard(
            &mut user,
            &[&quiet, a, &quiet, b, &quiet, c, &quiet].concat(),
        );
        for word in users {
            assert!(text.contains(word), "{word} is missing: {text}");
        }
    }
}

/// Dictates `sound` at the speed it was said, and measures the release.
fn dictated(engine: &mut NativeSttEngine, sound: &[f32]) -> (String, Duration) {
    let mut stream = engine.start_stream(&SttOptions::default()).unwrap();
    let began = Instant::now();
    for (at, part) in sound.chunks(480).enumerate() {
        let due = Duration::from_millis(30 * at as u64);
        std::thread::sleep(due.saturating_sub(began.elapsed()));
        stream.feed(part).unwrap();
    }
    let released = Instant::now();
    let text = stream.finish().unwrap().text.to_lowercase();
    let took = released.elapsed();
    println!("{took:?} {text}");
    (text, took)
}

/// As on a PC without a graphics chip that Onset can use: the speaker model works while the user
/// talks, and the release waits for none of it.
#[test]
#[ignore = "needs two models"]
fn on_a_processor_the_release_does_not_wait_for_who_speaks() {
    let (speech, voices) = models();
    let quiet = vec![0.0; 600 * MS];
    let cpu = NativeBackend::Cpu;
    let mut everybody = engine_on(cpu, &speech, None);
    let mut user = engine_on(cpu, &speech, Some(voices));
    for text in [
        "The first draft of the plan is ready for everybody to read today.",
        "We can look at all of the open questions together tomorrow morning.",
    ] {
        dictated(&mut user, &say(USER, text, -26.0));
        let asked = Instant::now();
        while user.learned_voice().is_none() {
            assert!(asked.elapsed() < Duration::from_secs(10), "nothing learned");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let first = say(USER, "Please move the meeting to Thursday.", -26.0);
    let other = say(OTHER, "The kitchen window was open all night.", -42.0);
    let last = say(
        USER,
        "Then send everybody the new calendar entry, and ask them to bring their notes.",
        -26.0,
    );
    let sound = [&quiet[..], &first, &quiet, &other, &quiet, &last].concat();
    let mut with = Vec::new();
    let mut without = Vec::new();
    for _ in 0..3 {
        let (text, took) = dictated(&mut user, &sound);
        for word in ["thursday", "send", "calendar", "notes"] {
            assert!(text.contains(word), "{word} is missing: {text}");
        }
        assert!(!text.contains("kitchen"), "{text}");
        with.push(took);
        without.push(dictated(&mut everybody, &sound).1);
    }
    with.sort();
    without.sort();
    assert!(
        with[1] <= without[1] + Duration::from_millis(60),
        "{with:?} against {without:?}"
    );
}

/// How a helper is made to leave.
#[derive(Clone, Copy, Debug)]
enum Leaves {
    /// Told to.
    Told,
    /// Whoever started it is gone.
    Alone,
    /// It was sent something it cannot read.
    Confused,
}

struct Helper {
    stdin: ChildStdin,
    answers: BufReader<ChildStdout>,
}

impl Helper {
    fn tell(&mut self, request: &Request) {
        write_request(&mut self.stdin, request, DEFAULT_MAX_FRAME_BYTES).unwrap();
    }

    fn ask(&mut self, request: &Request) {
        self.tell(request);
        loop {
            let answer = read_response(&mut self.answers, DEFAULT_MAX_FRAME_BYTES);
            match answer.unwrap().expect("an answer") {
                Response::StreamLive { .. } | Response::LearnedVoice { .. } => {}
                Response::Error(error) => panic!("{error:?}"),
                _ => return,
            }
        }
    }
}

/// Starts the real helper, has it load both models, feeds it `sound`, and makes it leave
/// `after_ms` later. Says how it ended.
fn leave(speech: &Path, voices: &Path, sound: &[f32], after_ms: u64, how: Leaves) -> ExitStatus {
    let path = |path: &Path| path.to_str().unwrap().to_owned();
    let mut child = Command::new(
        std::env::var_os("INFLECT_STT_WORKER")
            .unwrap_or_else(|| env!("CARGO_BIN_EXE_inflect-stt-worker").into()),
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .unwrap();
    let mut helper = Helper {
        stdin: child.stdin.take().unwrap(),
        answers: BufReader::new(child.stdout.take().unwrap()),
    };
    helper.tell(&Request::OwnVoice {
        model_path: Some(path(voices)),
    });
    helper.ask(&Request::Load {
        model_path: path(speech),
    });
    if !sound.is_empty() {
        // The speaker model has to be there to listen.
        std::thread::sleep(Duration::from_secs(3));
        let (stream_id, opts) = (1, SttOptions::default());
        helper.ask(&Request::StreamBegin { stream_id, opts });
        for part in sound.chunks(16_000) {
            let samples = part.to_vec();
            helper.ask(&Request::StreamFeed { stream_id, samples });
        }
    }
    std::thread::sleep(Duration::from_millis(after_ms));
    match how {
        Leaves::Told => helper.ask(&Request::Shutdown),
        Leaves::Alone => {}
        Leaves::Confused => helper.stdin.write_all(&[1, 0, 0, 0, 0xff]).unwrap(),
    }
    drop(helper);
    child.wait().unwrap()
}

/// The speaker model loads and listens beside the requests, so it may be at work when the helper
/// has to go.
#[test]
#[ignore = "needs two models"]
fn the_helper_leaves_cleanly_whatever_the_speaker_model_is_doing() {
    let (speech, voices) = models();
    let text = "The first draft of the plan is ready for everybody to read. ";
    let mut sound = say(USER, &text.repeat(9), -26.0);
    sound.truncate(24_000 * MS);
    let mut aborted = Vec::new();
    for how in [Leaves::Told, Leaves::Alone, Leaves::Confused] {
        for (sound, after_ms) in [
            (&[][..], 0),
            (&[], 10),
            (&[], 50),
            (&[], 120),
            (&[], 300),
            (&[], 800),
            (&sound, 0),
            (&sound, 20),
            (&sound, 100),
            (&sound, 400),
        ] {
            let ended = leave(&speech, &voices, sound, after_ms, how);
            if !ended.success() {
                let doing = if sound.is_empty() { "loads" } else { "listens" };
                aborted.push(format!("{how:?} {after_ms} ms, {doing}: {ended}"));
            }
        }
    }
    assert!(aborted.is_empty(), "{aborted:#?}");
}
