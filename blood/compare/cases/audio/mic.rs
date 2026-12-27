use crate::table::Module;
use crate::texts::Random;
use inflect_core::{AudioSource, WarmPolicy};
use open_audio::mic::inside::{fault, play, pretend};
use open_audio::transport::inside::kind_of_transport;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What somebody or the system does with a microphone.
#[derive(Serialize, Deserialize, Clone)]
enum Act {
    Arm { device: Option<String> },
    Disarm,
    Start { device: Option<String> },
    Drain,
    Stop,
    Policy { preroll_ms: u32 },
    /// Samples as the bits of an `f32`.
    Play { bits: Vec<u32> },
    /// The same as whole numbers of 16 bits, between -1 and 1.
    PlayWhole { bits: Vec<u32> },
    Fault { code: u8 },
    /// Whether the next microphones do not open.
    Refuse { refuses: bool },
}

#[derive(Serialize, Deserialize)]
struct Script {
    rate: u32,
    channels: u16,
    room: usize,
    preroll_ms: u32,
    acts: Vec<Act>,
}

fn samples(channels: u16, odd: bool, random: &mut Random) -> Vec<u32> {
    let frames = *random.pick(&[1, 3, 64, 256, 256, 511, 512, 513, 700]);
    let turn = random.fraction() as f32;
    (0..frames * usize::from(channels))
        .map(|i| {
            let sample = (i as f32 * turn).sin() * 0.9;
            if odd && random.one_in(40) {
                *random.pick(&[f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -0.0, 1e30, 1e-42, 3.4e38, -7.0])
            } else {
                sample
            }
            .to_bits()
        })
        .collect()
}

fn script(random: &mut Random) -> Script {
    let channels = *random.mostly(&[1, 2], &[3, 4, 9]);
    let device = |random: &mut Random| random.pick(&[None, None, None, Some("a".to_owned()), Some("b".to_owned())]).clone();
    let acts = (0..4 + random.below(24))
        .map(|_| match random.below(24) {
            0..=1 => Act::Arm { device: device(random) },
            2 => Act::Disarm,
            3..=6 => Act::Start { device: device(random) },
            7..=10 => Act::Drain,
            11..=12 => Act::Stop,
            13 => Act::Policy { preroll_ms: *random.pick(&[0, 1, 5, 20, 100]) },
            14..=19 => Act::Play { bits: samples(channels, random.one_in(3), random) },
            20..=21 => Act::PlayWhole { bits: samples(channels, false, random) },
            22 => Act::Fault { code: random.below(5) as u8 },
            _ => Act::Refuse { refuses: random.one_in(3) },
        })
        .collect();
    Script {
        rate: *random.pick(&[8_000, 16_000, 24_000, 44_100, 48_000, 96_000]),
        channels,
        room: *random.mostly(&[4_096, 100_000], &[1, 700]),
        preroll_ms: *random.pick(&[0, 0, 1, 5, 20, 100]),
        acts,
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|s| s.to_bits()).collect()
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let scripts: Vec<Script> = (0..6_000).map(|_| script(&mut random)).collect();
    module.case("script", scripts, |script| {
        let (mut mic, all) = pretend(script.rate, script.channels, script.room, script.preroll_ms);
        let mut told: Vec<Value> = Vec::new();
        for act in &script.acts {
            let mut out = Vec::new();
            let result = match act {
                Act::Arm { device } => mic.arm(device.as_deref()),
                Act::Disarm => Ok(mic.disarm()),
                Act::Start { device } => mic.start(device.as_deref()),
                Act::Drain => mic.drain(&mut out).map(|n| assert_eq!(n, out.len())),
                Act::Stop => mic.stop().map(|rest| out = rest),
                Act::Policy { preroll_ms } => mic.set_warm_policy(WarmPolicy { unload_after_idle_secs: None, preroll_ms: *preroll_ms }),
                Act::Play { bits } => Ok(play(&all, &floats(bits), false)),
                Act::PlayWhole { bits } => Ok(play(&all, &floats(bits), true)),
                Act::Fault { code } => Ok(fault(&all, *code)),
                Act::Refuse { refuses } => Ok(all.lock().unwrap().refuses = *refuses),
            };
            let level = mic.level();
            let all = all.lock().unwrap();
            told.push(json!({
                "said": result.map_or_else(|why| why.to_string(), |()| String::new()),
                "out": bits(&out),
                "level": bits(&[level.rms, level.peak]),
                "armed": mic.is_armed(),
                "recording": mic.is_recording(),
                "dropped": mic.dropped_samples(),
                "overloads": mic.xrun_count(),
                "microphone": mic.microphone(),
                "open": all.now,
                "ever": all.ever,
            }));
        }
        told
    });
    let mut codes: Vec<u32> = ["bltn", "blue", "blea", "usb ", "virt", "ccwd", "ccwl", "ccap", "hdmi", "grup", "airp", "BLTN"]
        .iter()
        .map(|name| u32::from_be_bytes(name.as_bytes().try_into().unwrap()))
        .collect();
    codes.extend([0, 1, u32::MAX]);
    let near: Vec<u32> = codes.iter().flat_map(|code| [code.wrapping_add(1), code.wrapping_sub(1), code.swap_bytes()]).collect();
    codes.extend(near);
    module.case("kind", codes, |code| kind_of_transport(*code));
}

pub fn floats(bits: &[u32]) -> Vec<f32> {
    bits.iter().map(|bits| f32::from_bits(*bits)).collect()
}
