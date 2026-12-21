//! Onset with updates from a folder, signed by a throwaway key, for the Wine check
//! (`scripts/wine/run-checks-in-vm.py`, step 6d). It is the whole app: only the feed, the key it
//! trusts and its own build number differ. The shipped app has none of this.
//!
//!   update-check.exe make-feed <folder> <setup program> <version> <build>
//!     Makes a new key, and writes the setup program, the signed release information and the
//!     public key to <folder>.
//!   update-check.exe
//!     Runs Onset as build 1 with the feed in the folder that `ONSET_TEST_FEED` names.

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::main()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("update-check.exe requires Windows.");
    std::process::ExitCode::FAILURE
}

#[cfg(windows)]
mod windows {
    use inflect_core::{BuildChannel, BuildInfo};
    use inflect_update::{
        Asset, Manifest, UpdatePolicy, current_platform, decode_verifying_key, encode_signature,
        encode_verifying_key, generate_keypair, sign_bytes,
    };
    use inflect_windows::{Sources, UpdateSource, run_app_with};
    use sha2::{Digest, Sha256};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::ExitCode;
    use std::time::Duration;

    const KEY_FILE: &str = "public-key.txt";

    pub fn main() -> ExitCode {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if let [command, folder, setup, version, build] = args.as_slice()
            && command == "make-feed"
        {
            make_feed(Path::new(folder), Path::new(setup), version, build);
            return ExitCode::SUCCESS;
        }
        assert!(args.is_empty(), "see the top of update-check.rs");
        let folder = PathBuf::from(std::env::var_os("ONSET_TEST_FEED").expect("ONSET_TEST_FEED"));
        let key = fs::read_to_string(folder.join(KEY_FILE)).expect("read the public key");
        let key = decode_verifying_key(&key).expect("a public key");
        let feed = folder_url(&folder);
        let mut sources = Sources::shipped();
        sources.updates = UpdateSource {
            build: BuildInfo {
                version: "0.0.1",
                build: 1,
                channel: BuildChannel::Stable,
            },
            // Short enough to watch a setup that hangs.
            setup_limit: Duration::from_secs(20),
            policy: Some(UpdatePolicy::for_test(key, feed.clone(), feed)),
        };
        run_app_with(sources)
    }

    fn folder_url(folder: &Path) -> String {
        format!(
            "file:///{}",
            folder.display().to_string().replace('\\', "/")
        )
    }

    fn make_feed(folder: &Path, setup: &Path, version: &str, build: &str) {
        fs::create_dir_all(folder).expect("create the feed folder");
        let program = fs::read(setup).expect("read the setup program");
        let name = format!("Onset-Setup-{version}.exe");
        fs::write(folder.join(&name), &program).expect("copy the setup program");
        let asset = Asset {
            url: format!("{}/{name}", folder_url(folder)),
            size: program.len() as u64,
            sha256: Sha256::digest(&program)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
        };
        let (secret, public) = generate_keypair().expect("make a key");
        let manifest = Manifest {
            schema: 1,
            channel: inflect_core::UpdateChannel::Stable,
            version: version.to_owned(),
            build: build.parse().expect("a build number"),
            commit: "0".repeat(40),
            published: "2026-12-21T00:00:00Z".to_owned(),
            notes_url: inflect_update::REPO_RELEASES_URL.to_owned(),
            min_os: BTreeMap::new(),
            assets: BTreeMap::from([(current_platform().to_owned(), asset)]),
        };
        let manifest = serde_json::to_vec(&manifest).expect("write the manifest");
        let signature = encode_signature(&sign_bytes(&secret, &manifest));
        fs::write(folder.join("onset-stable.json"), &manifest).expect("save the manifest");
        fs::write(folder.join("onset-stable.json.sig"), signature).expect("save the signature");
        fs::write(folder.join(KEY_FILE), encode_verifying_key(&public)).expect("save the key");
    }
}
