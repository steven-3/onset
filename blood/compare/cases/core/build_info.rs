use crate::table::Module;
use inflect_core::{BuildChannel, BuildInfo, UpdateChannel, format_cf_bundle_version};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Info {
    version: String,
    build: u64,
    channel: BuildChannel,
}

pub fn cases(module: &mut Module) {
    let texts = module.some_texts(3_000);
    module.case("parse", texts.iter().cloned(), |raw| UpdateChannel::parse(raw));
    module.case("from_compiled", texts.iter().cloned(), |raw| BuildChannel::from_compiled(raw));
    let mut random = module.random();
    let builds: Vec<u64> = (0..5_000)
        .map(|_| if random.one_in(3) { 202_600_000_000 + random.next() % 99_999_999 } else { random.next() >> random.below(64) })
        .chain([0, u64::MAX])
        .collect();
    let infos: Vec<Info> = builds
        .iter()
        .map(|&build| Info {
            version: random.pick(&texts).clone(),
            build,
            channel: *random.pick(&[BuildChannel::Stable, BuildChannel::Nightly, BuildChannel::Dev]),
        })
        .collect();
    module.case("told", infos, |info| {
        let version: &'static str = String::leak(info.version.clone());
        let info = BuildInfo { version, build: info.build, channel: info.channel };
        json!({"stamp": info.stamp(), "is_dev": info.is_dev(), "update_channel": info.default_update_channel()})
    });
    module.case("current", [true], |_| {
        let info = BuildInfo::current();
        json!({"version": info.version, "build": info.build, "channel": info.channel})
    });
    module.case("cf_bundle_version", builds, |&build| format_cf_bundle_version(build));
    module.saved::<UpdateChannel>("update_channel", &["\"nightly\"".to_owned()], 2_000);
}
