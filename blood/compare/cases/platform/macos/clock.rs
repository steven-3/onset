use crate::table::Module;
use open_platform::macos::clock::{MachTimebase, resolve_event_time_at};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Moment {
    raw: u64,
    numer: u32,
    denom: u32,
    now_ns: u64,
    now_epoch_ms: u64,
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut any = move |n: usize| random.below(n) as u64;
    let moments: Vec<Moment> = (0..200_000)
        .map(|_| {
            let (numer, denom) = [(1, 1), (125, 3), (125, 3), (125, 3), (24, 24), (0, 3), (3, 0), (u32::MAX, 1), (u32::MAX, u32::MAX - 1), (1, u32::MAX)][any(10) as usize];
            // From just after the start of the Mac to years later.
            let now_ns = match any(4) {
                0 => any(12_000_000_000),
                1 => u64::MAX - any(1_000),
                _ => any(100_000_000) * 1_000_000_000 + any(1_000_000_000),
            };
            let near = now_ns.wrapping_add(1_000_000_000).wrapping_sub([any(8_000_000_000), any(1_100_000_000), 6_000_000_000, 6_000_000_001, 1_000_000_000][any(5) as usize]);
            let raw = match any(8) {
                0 => 0,
                1 => any(usize::MAX),
                2 | 3 => near,
                _ if numer > 0 => (u128::from(near) * u128::from(denom) / u128::from(numer)) as u64,
                _ => near,
            };
            Moment { raw, numer, denom, now_ns, now_epoch_ms: if any(20) == 0 { any(3_000) } else { 1_766_142_485_000 + any(1_000_000) } }
        })
        .collect();
    module.case("resolve", moments, |m| {
        let time = resolve_event_time_at(m.raw, MachTimebase { numer: m.numer, denom: m.denom }, m.now_ns, m.now_epoch_ms);
        json!({"unit": time.unit, "uptime_ns": time.uptime_ns, "epoch_ms": time.epoch_ms})
    });
}
