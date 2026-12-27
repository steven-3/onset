use crate::table::Module;
use inflect_core::{ModeId, SessionId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct Parts {
    prefix: String,
    ms: u64,
    process: u64,
    seq: u64,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let parts: Vec<Parts> = module
        .some_texts(2_000)
        .into_iter()
        .map(|prefix| Parts {
            prefix,
            ms: random.next() >> random.below(64),
            process: random.next() >> random.below(64),
            seq: random.next() >> random.below(64),
        })
        .collect();
    // `inflect_core::unique_id` reads the clock, so this is its format.
    module.case("unique_id", parts, |p| {
        format!("{}-{}-{:016x}-{}", p.prefix, p.ms, p.process, p.seq)
    });
    let numbers = || (0..1_000).chain(u64::MAX - 1_000..=u64::MAX).map(SessionId);
    module.case("next", numbers(), |id| id.next());
    module.case("show", numbers(), ToString::to_string);
    module.saved::<ModeId>("mode", &["\"clean\"".to_owned()], 2_000);
    module.saved::<SessionId>("session", &["7".to_owned()], 2_000);
}
