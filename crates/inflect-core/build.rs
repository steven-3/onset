use std::env;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=ONSET_VERSION");
    println!("cargo:rerun-if-env-changed=ONSET_BUILD");
    println!("cargo:rerun-if-env-changed=ONSET_CHANNEL");

    let pkg_version = env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let version = non_empty_env("ONSET_VERSION").unwrap_or(pkg_version);

    let build: u64 = match non_empty_env("ONSET_BUILD") {
        Some(raw) => raw
            .parse::<u64>()
            .unwrap_or_else(|err| panic!("ONSET_BUILD='{raw}' must be an unsigned integer: {err}")),
        None => 0,
    };

    let channel = match non_empty_env("ONSET_CHANNEL") {
        Some(raw) => {
            let lower = raw.to_ascii_lowercase();
            match lower.as_str() {
                "stable" | "nightly" | "dev" => lower,
                _ => panic!("ONSET_CHANNEL='{raw}' must be one of: stable, nightly, dev"),
            }
        }
        None => "dev".to_owned(),
    };

    println!("cargo:rustc-env=INFLECT_COMPILED_VERSION={version}");
    println!("cargo:rustc-env=INFLECT_COMPILED_BUILD={build}");
    println!("cargo:rustc-env=INFLECT_COMPILED_CHANNEL={channel}");
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name).ok().and_then(|value| {
        let trimmed = value.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}
