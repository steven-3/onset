//! Only the user's words are written while somebody else talks in the room, with the real
//! recognizer and the real speaker model.
//!
//! Needs macOS voices, Cohere Transcribe 2 Nano in the models folder, and the path of
//! `Nemotron-3-Diarization-Q8_0.gguf` in `INFLECT_OWN_VOICE_MODEL`. Without them it says so and
//! passes.
#![cfg(all(feature = "native", target_os = "macos"))]

use inflect_core::{SttEngine, SttOptions};
use inflect_stt::native::{NativeConfig, NativeSttEngine};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const MODEL_FILE: &str = "cohere-transcribe-2.0-nano-Q8_0.gguf";
const MS: usize = 16;

fn models() -> Option<(PathBuf, PathBuf)> {
    let dir = std::env::var_os("INFLECT_MODELS_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| PathBuf::from(h).join("Library/Application Support/Inflect/models"))
        })?;
    let voices = PathBuf::from(std::env::var_os("INFLECT_OWN_VOICE_MODEL")?);
    let speech = dir.join(MODEL_FILE);
    (speech.is_file() && voices.is_file()).then_some((speech, voices))
}

/// `text` in a macOS voice at `level` dBFS.
fn say(voice: &str, text: &str, level: f32) -> Vec<f32> {
    let dir = std::env::temp_dir().join(format!("own-voice-{}-{voice}", std::process::id()));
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
    let own_voice = voices.is_some();
    let mut engine = NativeSttEngine::with_config(NativeConfig {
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
    stream.finish().unwrap().text.to_lowercase()
}

#[test]
fn somebody_across_the_room_is_not_written_down() {
    let Some((speech, voices)) = models() else {
        eprintln!("skipped: no models");
        return;
    };
    let quiet = vec![0.0; 600 * MS];
    let first = say(
        "Samantha",
        "Please move the meeting to Thursday afternoon.",
        -26.0,
    );
    let last = say(
        "Samantha",
        "Then send everybody the new calendar entry.",
        -26.0,
    );
    let other = "The kitchen window was open all night and the cat went out.";
    let with = |level: f32| {
        let other = say("Daniel", other, level);
        [&quiet[..], &first, &quiet, &other, &quiet, &last, &quiet].concat()
    };
    let alone = [&quiet[..], &first, &quiet, &last, &quiet].concat();

    let mut everybody = engine(&speech, None);
    let mut user = engine(&speech, Some(voices));
    assert_eq!(heard(&mut user, &alone), heard(&mut everybody, &alone));

    let far = with(-42.0);
    assert!(heard(&mut everybody, &far).contains("kitchen"));
    let text = heard(&mut user, &far);
    for word in ["thursday", "afternoon", "then", "send", "calendar", "entry"] {
        assert!(text.contains(word), "{word} is missing: {text}");
    }
    for word in ["kitchen", "window", "night", "cat"] {
        assert!(!text.contains(word), "{word} got in: {text}");
    }

    // Beside each other at the microphone they take turns, and both are written down.
    let near = heard(&mut user, &with(-28.0));
    assert!(
        near.contains("kitchen") && near.contains("calendar"),
        "{near}"
    );
}
