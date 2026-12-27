use super::audio_mic::floats;
use super::core_voice::{noise, span, spoken};
use crate::table::Module;
use crate::texts::Random;
use inflect_core::{AudioLevel, InflectError};
use open_audio::{LevelMeter, SpeechGate, StreamingResampler, fold_to_mono, measure_level, resample_to_16k_mono, trim_to_speech};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|s| s.to_bits()).collect()
}

fn level(level: AudioLevel) -> Vec<u32> {
    bits(&[level.rms, level.peak])
}

/// Made-up sound, now and then with samples that no microphone should give.
fn sound(samples: usize, random: &mut Random) -> Vec<u32> {
    let (turn, odd) = (random.fraction() as f32, random.one_in(4));
    let loud = 10f32.powi(-(random.below(6) as i32));
    (0..samples)
        .map(|i| {
            if odd && random.one_in(50) {
                *random.pick(&[f32::NAN, -f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0, 1e30, 1e-42, f32::MAX, f32::MIN])
            } else {
                ((i as f32 * turn).sin() + random.fraction() as f32 - 0.5) * loud
            }
            .to_bits()
        })
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Interleaved {
    sound: Vec<u32>,
    rate: u32,
    channels: u16,
}

#[derive(Serialize, Deserialize)]
struct Parts {
    rate: u32,
    parts: Vec<Vec<u32>>,
    /// After which part all is forgotten.
    reset: usize,
}

const RATES: &[u32] = &[16_000, 44_100, 48_000, 48_000, 44_100, 8_000, 11_025, 22_050, 24_000, 32_000, 88_200, 96_000, 192_000];

fn told(result: Result<Vec<f32>, InflectError>) -> serde_json::Value {
    match result {
        Ok(out) => json!({"out": bits(&out), "said": ""}),
        Err(why) => json!({"out": [], "said": why.to_string()}),
    }
}

#[derive(Serialize, Deserialize)]
struct Heard {
    /// Whole numbers of 16 bits.
    sound: Vec<i16>,
    part: usize,
}

fn heard(said: &[Vec<f32>], random: &mut Random) -> Heard {
    let mut sound = Vec::new();
    for _ in 0..1 + random.below(5) {
        let long = random.below(40_000);
        match random.below(4) {
            0 => sound.extend(vec![0.0; long]),
            1 => sound.extend(noise(long, 10f32.powi(-(random.below(5) as i32)), random)),
            _ if !said.is_empty() => {
                let line = random.pick(said);
                let from = random.below(line.len());
                let quiet = 10f32.powf(-(random.fraction() as f32) * 2.0);
                sound.extend(line[from..].iter().take(long).map(|s| s * quiet));
            }
            _ => sound.extend((0..long).map(|i| (i as f32 * 0.05).sin() * f32::from(u8::from(i % 3_200 < 2_400)) * 0.1)),
        }
    }
    Heard {
        sound: sound.iter().map(|s| (s * 32_767.0) as i16).collect(),
        part: *random.mostly(&[240, 1_600, 5_000], &[1, 160, 777, 1_000_000]),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let some = |random: &mut Random, n: usize, most: usize| (0..n).map(|_| { let long = random.below(most); sound(long, random) }).collect::<Vec<_>>();
    module.case("measure", some(&mut random, 4_000, 600), |it| level(measure_level(&floats(it))));
    let levels: Vec<[u32; 2]> = (0..20_000)
        .map(|_| {
            let any = |random: &mut Random| if random.one_in(2) { random.next() as u32 } else { (random.fraction() as f32).to_bits() };
            [any(&mut random), any(&mut random)]
        })
        .collect();
    module.case("meter", levels, |it| {
        let meter = LevelMeter::new();
        meter.update(AudioLevel { rms: f32::from_bits(it[0]), peak: f32::from_bits(it[1]) });
        level(meter.current())
    });

    let interleaved: Vec<Interleaved> = (0..5_000)
        .map(|_| {
            let channels = *random.mostly(&[1, 2, 2, 3], &[0, 4, 6, 64, u16::MAX]);
            let even = random.below(400) * usize::from(channels.min(8));
            let long = even + usize::from(random.one_in(12));
            Interleaved { sound: sound(long, &mut random), rate: *random.mostly(RATES, &[0, 700, 3_333, 15_999, 16_001, 37_800, 250_000]), channels }
        })
        .collect();
    module.case("fold", interleaved.iter().map(|it| Interleaved { sound: it.sound.clone(), ..*it }), |it| {
        let mut out = vec![1.0];
        told(fold_to_mono(&floats(&it.sound), it.channels, &mut out).map(|_| out))
    });
    module.case("resample", interleaved, |it| told(resample_to_16k_mono(&floats(&it.sound), it.rate, it.channels)));
    let parts: Vec<Parts> = (0..1_500)
        .map(|_| {
            let parts = (0..1 + random.below(12)).map(|_| { let long = *random.pick(&[0, 1, 5, 64, 137, 256, 512, 900]); sound(long, &mut random) }).collect();
            Parts { rate: *random.mostly(RATES, &[16_001, 37_800, 7_999]), parts, reset: random.below(30) }
        })
        .collect();
    module.case("resample_parts", parts, |it| {
        let mut resampler = StreamingResampler::new(it.rate, 1).unwrap();
        let mut out = Vec::new();
        let mut lengths = Vec::new();
        for (i, part) in it.parts.iter().enumerate() {
            resampler.process_mono(&floats(part), &mut out);
            if i == it.reset {
                resampler.reset();
            }
            lengths.push(out.len());
        }
        resampler.flush(&mut out);
        json!({"out": bits(&out), "lengths": lengths})
    });

    let said = spoken();
    let all: Vec<Heard> = (0..250).map(|_| heard(&said, &mut random)).collect();
    module.case("gate", all, |it| {
        let sound = super::core_voice::samples(&it.sound);
        let mut gate = SpeechGate::new();
        let mut out = Vec::new();
        let (mut passed, mut since_talk) = (Vec::new(), Vec::new());
        let mut at = 0;
        while at < sound.len() {
            at = (at + it.part).min(sound.len());
            gate.pass(&sound[..at], &mut out);
            if passed.len() < 500 {
                passed.push(out.len());
                since_talk.push(gate.since_talk());
            }
        }
        // A mark where two parts that are far apart in the recording meet.
        let marks: Vec<u32> = bits(&out).chunks(97).map(|part| part.iter().fold(0u32, |all, s| all.rotate_left(5) ^ s)).collect();
        let kept = trim_to_speech(&sound);
        let from = if kept.is_empty() { 0 } else { kept.as_ptr().addr().wrapping_sub(sound.as_ptr().addr()) / 4 };
        json!({
            "out": marks,
            "passed": passed,
            "since_talk": since_talk,
            "had_speech": gate.had_speech(),
            "speech": gate.speech().map(|part| span(&part)),
            "without_a_voice": gate.sound_without_a_voice().map(|part| span(&part)),
            "trimmed": span(&(from..from + kept.len())),
        })
    });
}
