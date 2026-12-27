use crate::core_voice::{noise, samples};
use crate::table::Module;
use crate::texts::Random;
use inflect_core::own_voice::{Turn, remember, silenced, voices, without};
use serde::{Deserialize, Serialize};
use std::ops::Range;

#[derive(Serialize, Deserialize, Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

/// One recording, and what is known. The twin of `Heard` in `own_voice.blood`.
#[derive(Serialize, Deserialize)]
struct Heard {
    sound: Vec<i16>,
    /// Earlier dictations by one person each.
    before: Vec<Vec<i16>>,
    settled: Vec<Span>,
    /// Which look fails, when one does.
    fails_at: Option<usize>,
}

#[derive(Serialize, Deserialize, Clone)]
struct Cut {
    sound: Vec<i16>,
    start: usize,
    parts: Vec<Span>,
}

const RATE: usize = 16_000;

/// Tells people apart by how often the sound crosses zero, as well as the speaker model does with
/// real ones.
fn ear(sound: &[f32]) -> Vec<Turn> {
    const PART: usize = 800;
    let mut turns: Vec<Turn> = Vec::new();
    for (i, part) in sound.as_chunks::<PART>().0.iter().enumerate() {
        let power = part.iter().map(|s| s * s).sum::<f32>() / PART as f32;
        if power < 0.000_02 {
            continue;
        }
        // From the first loud sample to the last, and how often those change sides.
        let (mut first, mut last, mut crossed, mut above) = (None, 0, 0, false);
        for (i, s) in part.iter().enumerate().filter(|(_, s)| *s * *s > power / 4.0) {
            crossed += usize::from(first.is_some() && (*s > 0.0) != above);
            first = first.or(Some(i));
            (last, above) = (i, *s > 0.0);
        }
        let long = last - first.unwrap_or(0);
        let voice = match (crossed * PART).checked_div(long).unwrap_or(0) {
            0..15 => 0,
            15..26 => 1,
            _ => 2,
        };
        let (start, end) = (i * PART, (i + 1) * PART);
        match turns.last_mut() {
            Some(last) if last.voice == voice && start - last.end <= 2 * PART => last.end = end,
            _ => turns.push(Turn { voice, start, end }),
        }
    }
    turns
}

/// Syllables that sound at `hz`.
fn talk(samples: usize, hz: f32, level: f32) -> Vec<f32> {
    (0..samples)
        .map(|i| {
            let tone = (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin();
            f32::from(u8::from(i % 3_520 < 2_880)) * level * tone
        })
        .collect()
}

const VOICES: [f32; 3] = [120.0, 210.0, 330.0];

fn to_i16(sound: &[f32]) -> Vec<i16> {
    sound.iter().map(|s| (s * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16).collect()
}

/// People who talk after and through each other, the first voice mostly near and the others mostly
/// far.
fn talks(random: &mut Random) -> Vec<f32> {
    let mut sound = Vec::new();
    let room = 10f32.powf(-(random.fraction() as f32 * 30.0 + 60.0) / 20.0);
    for n in 0..1 + random.below(6) {
        let who = if n == 0 { 0 } else { *random.pick(&[0, 1, 1, 2]) };
        let near = if random.one_in(8) { who != 0 } else { who == 0 };
        let level = 10f32.powf(-(random.fraction() as f32 * 4.0 + if near { 14.0 } else { 28.0 }) / 20.0);
        let mut part = talk(RATE / 5 + random.below(4 * RATE), VOICES[who], level);
        if random.one_in(5) {
            let other = talk(part.len(), *random.pick(&VOICES), level * 0.5);
            let from = random.below(part.len());
            part[from..].iter_mut().zip(other).for_each(|(a, b)| *a += b);
        }
        sound.extend(part);
        sound.extend(vec![0.0; random.below(RATE)]);
    }
    let noise = noise(sound.len(), room, random);
    sound.iter_mut().zip(noise).for_each(|(s, n)| *s += n);
    sound
}

fn parts(long: usize, random: &mut Random) -> Vec<Span> {
    let mut at = random.below(4_000);
    let mut parts = Vec::new();
    while at < long && random.below(6) > 0 {
        let end = at + 1 + random.below(20_000);
        parts.push(Span { start: at / 160 * 160, end: end.div_ceil(160) * 160 });
        at = end + 200 + random.below(20_000);
    }
    parts
}

fn ranges(parts: &[Span]) -> Vec<Range<usize>> {
    parts.iter().map(|part| part.start..part.end).collect()
}

#[derive(Serialize)]
struct LookedAt {
    long: usize,
    power: Vec<f32>,
}

#[derive(Serialize)]
struct Found {
    others: Vec<Span>,
    alone: Option<Vec<f32>>,
}

#[derive(Serialize)]
struct Told {
    voices: Option<Found>,
    looks: Vec<LookedAt>,
}

fn tell(heard: &Heard) -> Told {
    let mut known = Vec::new();
    for one in &heard.before {
        remember(&mut known, &samples(one));
    }
    let mut looks = Vec::new();
    let found = voices(&samples(&heard.sound), &known, &ranges(&heard.settled), |sound| {
        let power = sound.as_chunks::<1_600>().0.iter().map(|part| part.iter().map(|s| s * s).sum::<f32>() / 1_600.0);
        let failed = heard.fails_at == Some(looks.len());
        looks.push(LookedAt { long: sound.len(), power: power.collect() });
        (!failed).then(|| ear(sound))
    });
    let voices = found.map(|v| Found {
        others: v.others.iter().map(|part| Span { start: part.start, end: part.end }).collect(),
        alone: v.alone,
    });
    Told { voices, looks }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let heard: Vec<Heard> = (0..260)
        .map(|_| {
            let sound = talks(&mut random);
            let who = random.mostly(&[0], &[1, 2]);
            Heard {
                settled: if random.one_in(3) { parts(sound.len(), &mut random) } else { vec![] },
                before: (0..*random.mostly(&[2, 3], &[0, 1])).map(|_| to_i16(&talk(3 * RATE, VOICES[*who], 0.03))).collect(),
                sound: to_i16(&sound),
                fails_at: random.one_in(12).then(|| random.below(5)),
            }
        })
        .collect();
    // How far the looks go: one, one more, and those for a single stretch.
    let mut looks = [0; 4];
    let mut left_out = 0;
    for one in &heard {
        let told = tell(one);
        looks[told.looks.len().min(3)] += 1;
        left_out += usize::from(told.voices.is_some_and(|voices| !voices.others.is_empty()));
    }
    assert!(looks[1..].iter().all(|&n| n > 8) && left_out > 20, "{looks:?} looks, {left_out} with others");
    // `pow` and `exp` are not the same function on both sides, so a sound with an echo can differ
    // in its last bits. Who is left out, and how often it asks who speaks, has to be the same.
    module.near("voices", 1e-7, heard, tell);
    let cuts: Vec<Cut> = (0..300)
        .map(|_| {
            let long = random.below(50_000);
            let start = random.below(3) * 16_000;
            Cut {
                sound: to_i16(&noise(long, 0.1, &mut random)),
                start,
                parts: parts(start + long + 30_000, &mut random),
            }
        })
        .collect();
    module.case("silenced", cuts.iter().cloned(), |cut| {
        silenced(&samples(&cut.sound), cut.start, &ranges(&cut.parts)).into_owned()
    });
    module.case("without", cuts, |cut| without(&samples(&cut.sound), cut.start, &ranges(&cut.parts)).into_owned());
}
