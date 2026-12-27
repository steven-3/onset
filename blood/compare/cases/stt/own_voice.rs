use crate::table::Module;
use open_stt::native::own_voice::inside::{Step, followed};

// No look goes back further than the sound that is kept.
pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let all: Vec<Vec<Step>> = (0..400)
        .map(|_| {
            let mut end = 0;
            (0..1 + random.below(10))
                .map(|_| {
                    let sound = *random.pick(&[0, 1_600, 40_000, 200_000, 500_000]);
                    end += sound;
                    let mut at = 0;
                    let others = (0..random.below(4))
                        .map(|_| {
                            let start = at + random.below(60_000);
                            at = start + 1 + random.below(60_000);
                            (start, at)
                        })
                        .collect();
                    Step { sound, look: end.saturating_sub(random.below(300_000)) + *random.mostly(&[0], &[30_000]), others, alone: random.one_in(2), fails: random.one_in(6) }
                })
                .collect()
        })
        .collect();
    module.case("followed", all, |it| followed(it));
}
