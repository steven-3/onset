use crate::table::Module;
use inflect_core::{AudioDevice, AudioLevel, Microphone};

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let levels: Vec<AudioLevel> = (0..100_000)
        .map(|_| AudioLevel {
            rms: (random.fraction() * 1.2 - 0.1) as f32 / (1 << random.below(16)) as f32,
            peak: random.fraction() as f32,
        })
        .chain([AudioLevel::default()])
        .collect();
    // Both sides take a cube root of an `f32`, each from its own library: the last bit may differ.
    module.near("shown", 1e-6, levels, |level| level.shown_while_talking());
    let device = r#"{"id":"a-1","name":"A microphone","is_default":true}"#.to_owned();
    module.saved::<AudioDevice>("device", &[device], 5_000);
    let microphones: Vec<String> = [
        "built_in", "bluetooth", "usb", "virtual", "continuity", "other", "later", "BuiltIn",
    ]
    .iter()
    .map(|kind| format!(r#"{{"kind":"{kind}","sample_rate":48000}}"#))
    .collect();
    module.saved::<Microphone>("microphone", &microphones, 10_000);
}
