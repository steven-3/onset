use crate::table::Module;
use crate::texts::Random;
use inflect_core::voice::{
    VoiceTracker, holds_voice, is_guess_for_a_noise, sound_range, speech_range,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::ops::Range;
use std::process::Command;

/// 16 kHz sound, and in parts of how many samples it comes.
#[derive(Serialize, Deserialize, Clone)]
struct Sound {
    sound: Vec<i16>,
    part: usize,
}

const RATE: usize = 16_000;

pub fn samples(sound: &[i16]) -> Vec<f32> {
    sound.iter().map(|&s| f32::from(s) / 32_768.0).collect()
}

pub fn span(range: &Range<usize>) -> Value {
    json!({"start": range.start, "end": range.end})
}

/// What two of the voices of this Mac say, in 16 kHz sound. None on one that cannot speak.
pub fn spoken() -> Vec<Vec<f32>> {
    const LINES: &[&str] = &[
        "Stop. Can we move the test to six? Yes, thanks.",
        "She sells seashells, and the veils were soft as silk.",
        "Um, tell Marc that the partner has eight apples and a cat.",
    ];
    let folder = std::env::temp_dir().join(format!("onset-compare-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut all = Vec::new();
    for (voice, line) in [("Samantha", 0), ("Daniel", 1), ("Samantha", 2), ("Daniel", 0)] {
        let file = folder.join("said.wav");
        let said = Command::new("say")
            .args(["-v", voice, "--data-format=LEI16@16000", "-o"])
            .arg(&file)
            .arg(LINES[line])
            .status();
        if !said.is_ok_and(|status| status.success()) {
            continue;
        }
        let bytes = std::fs::read(&file).unwrap();
        let data = bytes.windows(4).position(|part| part == b"data").unwrap() + 8;
        let sound = bytes[data..].as_chunks().0.iter();
        all.push(sound.map(|two| f32::from(i16::from_le_bytes(*two)) / 32_768.0).collect());
    }
    std::fs::remove_dir_all(folder).unwrap();
    all
}

pub fn noise(samples: usize, rms: f32, random: &mut Random) -> Vec<f32> {
    let even = |random: &mut Random| random.fraction() as f32 - 0.5;
    (0..samples).map(|_| even(random) * 12f32.sqrt() * rms).collect()
}

/// Something that lasts for a moment: a voice, a whisper, a hiss, a click, a hum, or nothing.
fn piece(said: &[Vec<f32>], random: &mut Random) -> Vec<f32> {
    let long = RATE / 50 + random.below(RATE);
    let level = 10f32.powf(-(random.fraction() as f32 * 60.0 + 10.0) / 20.0);
    let turn = |hz: f32, i: usize| (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin();
    match random.below(8) {
        0 | 1 | 2 if !said.is_empty() => {
            let line = random.pick(said);
            let from = random.below(line.len());
            let to = (from + random.below(3 * RATE)).min(line.len());
            line[from..to].iter().map(|s| s * level * 8.0).collect()
        }
        3 => {
            let hz = 60.0 + random.fraction() as f32 * 380.0;
            let (on, all) = (80 + random.below(200), 120 + random.below(300));
            (0..long)
                .map(|i| {
                    let loud = i / 16 % all < on;
                    f32::from(u8::from(loud)) * level * (turn(hz, i) + 0.6 * turn(3.0 * hz, i))
                })
                .collect()
        }
        // Noise that rises and falls like syllables.
        4 => {
            let beat = 2.0 + random.fraction() as f32 * 6.0;
            let noise = noise(3 * long, level, random);
            noise.iter().enumerate().map(|(i, s)| s * (1.05 + turn(beat, i))).collect()
        }
        // The difference of one sample to the next is high.
        5 => noise(long / 3, level, random).windows(2).map(|w| w[1] - w[0]).collect(),
        6 => (0..random.below(400)).map(|_| if random.one_in(2) { level } else { -level }).collect(),
        _ => vec![0.0; long],
    }
}

fn sounds(random: &mut Random, count: usize) -> Vec<Sound> {
    let said = spoken();
    let to_i16 = |s: &f32| (s * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16;
    let mut all: Vec<Sound> = (0..count)
        .map(|_| {
            let mut sound: Vec<f32> = Vec::new();
            for _ in 0..random.below(7) {
                sound.extend(piece(&said, random));
            }
            let room = 10f32.powf(-(random.fraction() as f32 * 60.0 + 30.0) / 20.0);
            if !random.one_in(6) {
                let noise = noise(sound.len(), room, random);
                sound.iter_mut().zip(noise).for_each(|(s, n)| *s += n);
            }
            Sound {
                sound: sound.iter().map(to_i16).collect(),
                part: *random.pick(&[1, 160, 333, 512, 1_600, 4_096, 40_000]).max(&(sound.len() / 300)),
            }
        })
        .collect();
    all.extend(said.iter().map(|line| Sound { sound: line.iter().map(to_i16).collect(), part: 480 }));
    all
}

pub fn cases(module: &mut Module) {
    let sounds = sounds(&mut module.random(), 700);
    let found = |sounds: &[Sound], f: fn(&[f32]) -> bool| {
        sounds.iter().filter(|s| f(&samples(&s.sound))).count()
    };
    let speech = found(&sounds, |s| speech_range(s).is_some());
    let voices = found(&sounds, holds_voice);
    let half = sounds.len() / 5..sounds.len() * 19 / 20;
    assert!(half.contains(&speech) && half.contains(&voices), "{speech} with speech, {voices} with a voice");
    module.case("follow", sounds.iter().cloned(), |s| {
        let sound = samples(&s.sound);
        let mut voice = VoiceTracker::new();
        let after = sound.chunks(s.part).map(|part| {
            let found = voice.push(part);
            json!({"found": found.as_ref().map(span), "heard": voice.heard(), "until_frame": voice.until_frame(),
                "end": voice.end(), "quiet": voice.quiet(), "since_talk": voice.since_talk(),
                "words_end": voice.words_end(), "loud_sound": voice.loud_sound().as_ref().map(span)})
        });
        after.collect::<Vec<_>>()
    });
    module.case("speech_range", sounds.iter().cloned(), |s| speech_range(&samples(&s.sound)).as_ref().map(span));
    module.case("sound_range", sounds.iter().cloned(), |s| sound_range(&samples(&s.sound)).as_ref().map(span));
    module.case("holds_voice", sounds.iter().cloned(), |s| holds_voice(&samples(&s.sound)));
    let mut texts = module.texts();
    let guesses = ["Yeah.", "Thank", "you", "Mm-hmm", "…", "OK", "Hm!", "the", "Marc", "«so»"];
    let mut random = module.random();
    texts.extend((0..20_000).map(|_| {
        let words: Vec<&str> = (0..random.below(5)).map(|_| *random.pick(&guesses)).collect();
        words.join(random.pick(&[" ", "\n", "\u{a0}", ", ", "-"]))
    }));
    module.case("guess", texts, |text| is_guess_for_a_noise(text));
}
