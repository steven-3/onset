use crate::core_voice::{samples, spoken};
use crate::stt_vad::{dictation, mark};
use crate::table::Module;
use open_stt::loudness::{raise_soft_recording, raise_soft_speech, raise_soft_stretches};

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let said = spoken();
    let sounds: Vec<Vec<i16>> = (0..260)
        .map(|_| {
            // Two parts of a dictation, often one of them soft.
            let long = random.below(6);
            let mut sound = dictation(&said, long, &mut random);
            let long = random.below(4);
            let quiet = 10f32.powf(-(random.fraction() as f32) * 2.0);
            sound.extend(dictation(&said, long, &mut random).iter().map(|&s| (f32::from(s) * quiet) as i16));
            sound
        })
        .collect();
    let raised = sounds.iter().filter(|sound| mark(&raise_soft_stretches(&samples(sound))) != mark(&samples(sound))).count();
    assert!(raised > 20, "{raised} with soft stretches");
    module.case("recording", sounds.clone(), |sound| mark(&raise_soft_recording(&samples(sound))));
    // `ln` and `exp` differ in their last bit.
    let some = |sound: &[f32]| sound.iter().step_by(97).copied().collect::<Vec<_>>();
    module.near("stretches", 1e-6, sounds.clone(), |sound| some(&raise_soft_stretches(&samples(sound))));
    module.near("speech", 1e-6, sounds, |sound| some(&raise_soft_speech(&samples(sound))));
}
