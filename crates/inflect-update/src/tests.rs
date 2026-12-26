use crate::check::{
    RequestTimeouts, build_asset_agent, build_manifest_agent, get_following_allowed_redirects,
};
use crate::{
    ALLOWED_ASSET_URL_PREFIX, AvailableUpdate, CheckOutcome, REPO_RELEASES_URL, StagedUpdate,
    UpdateError, UpdatePolicy, check_for_update_with_policy, download_update_with_policy,
    encode_signature, generate_keypair, remove_stale_staged_files, sign_bytes, verify_staged,
};
use inflect_core::{BuildChannel, BuildInfo, UpdateChannel};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tempfile::TempDir;
use url::Url;

#[derive(Clone)]
enum MockResponse {
    Ok(Vec<u8>),
    Truncated {
        body: Vec<u8>,
        declared_length: u64,
    },
    SlowDrip {
        chunks: Vec<Vec<u8>>,
        delay: Duration,
    },
    Stalled {
        initial: Vec<u8>,
        declared_length: u64,
        stall_for: Duration,
    },
    Redirect {
        status: u16,
        location: String,
    },
    NotFound,
}

type RecordedRequest = (String, HashMap<String, String>);

struct MockServer {
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn current_build(build: u64, channel: BuildChannel) -> BuildInfo {
    BuildInfo {
        version: "0.1.0",
        build,
        channel,
    }
}

fn build_manifest_json(
    channel: &str,
    version: &str,
    build: u64,
    asset_url: Option<(&str, u64, &str)>,
) -> Vec<u8> {
    let assets = match asset_url {
        Some((url, size, sha)) => serde_json::json!({
            "macos-arm64": {
                "url": url,
                "size": size,
                "sha256": sha,
            }
        }),
        None => serde_json::json!({
            "windows-x64": {
                "url": "https://github.com/steven-3/onset/releases/download/nightly/Onset-Setup-0.2.0.exe",
                "size": 100,
                "sha256": "0".repeat(64),
            }
        }),
    };
    let doc = serde_json::json!({
        "schema": 1,
        "channel": channel,
        "version": version,
        "build": build,
        "commit": "0123456789abcdef0123456789abcdef01234567",
        "published": "2026-12-21T22:30:00Z",
        "notes_url": "https://github.com/steven-3/onset/releases/tag/nightly",
        "min_os": { "macos": "14.0", "windows": "10.0.19041" },
        "unknown_future_top_level": { "kept": false },
        "assets": assets,
    });
    serde_json::to_vec_pretty(&doc).unwrap()
}

const BUILD: u64 = 202612212230;

/// A manifest for build `BUILD` with the app at `asset`: its URL, size and SHA-256.
fn manifest(channel: UpdateChannel, asset: Option<(&str, u64, &str)>) -> Vec<u8> {
    match channel {
        UpdateChannel::Stable => build_manifest_json("stable", "0.2.0", BUILD, asset),
        UpdateChannel::Nightly => {
            build_manifest_json("nightly", "0.2.0-nightly.20261221", BUILD, asset)
        }
    }
}

/// A server with a signed feed, and a policy that trusts it.
struct Feed {
    server: MockServer,
    channel: UpdateChannel,
    policy: UpdatePolicy,
}

impl Feed {
    /// Serves what `manifest` makes of the URL of the app, and `app` there.
    fn new(
        channel: UpdateChannel,
        manifest: impl FnOnce(&str) -> Vec<u8>,
        app: MockResponse,
    ) -> Self {
        Self::signed(channel, manifest, app, |_, signature| signature)
    }

    /// The same, after `tamper` had the manifest and its signature.
    fn signed(
        channel: UpdateChannel,
        manifest: impl FnOnce(&str) -> Vec<u8>,
        app: MockResponse,
        tamper: impl FnOnce(&mut Vec<u8>, String) -> String,
    ) -> Self {
        let (signing, verifying) = generate_keypair().unwrap();
        let (server, base_url) = start_server_with(|base| {
            let mut manifest = manifest(&format!("{base}/downloads/app.zip"));
            let signature = encode_signature(&sign_bytes(&signing, &manifest));
            let signature = tamper(&mut manifest, signature);
            let feed = format!("/onset-{}.json", channel.as_str());
            HashMap::from([
                (format!("{feed}.sig"), MockResponse::Ok(signature.into())),
                (feed, MockResponse::Ok(manifest)),
                ("/downloads/app.zip".to_owned(), app),
            ])
        });
        Self {
            server,
            channel,
            policy: UpdatePolicy::for_test(
                verifying,
                base_url.clone(),
                format!("{base_url}/downloads/"),
            ),
        }
    }

    /// A nightly feed whose app is `payload`, and `app` for whoever downloads it.
    fn with_app(payload: &[u8], app: MockResponse) -> Self {
        let (size, sha) = (payload.len() as u64, sha256_hex(payload));
        Self::new(
            UpdateChannel::Nightly,
            |url| manifest(UpdateChannel::Nightly, Some((url, size, &sha))),
            app,
        )
    }

    fn running(&self, build: u64) -> BuildInfo {
        current_build(
            build,
            match self.channel {
                UpdateChannel::Stable => BuildChannel::Stable,
                UpdateChannel::Nightly => BuildChannel::Nightly,
            },
        )
    }

    /// What build `build` hears of this feed.
    fn check(&self, build: u64) -> Result<CheckOutcome, UpdateError> {
        check_for_update_with_policy(
            self.channel,
            self.running(build),
            "macos-arm64",
            &self.policy,
        )
    }

    fn update(&self) -> AvailableUpdate {
        match self.check(BUILD - 1) {
            Ok(CheckOutcome::Available(update)) => update,
            other => panic!("expected Available, got {other:?}"),
        }
    }

    fn download(&self, staging: &Path) -> Result<StagedUpdate, UpdateError> {
        download_update_with_policy(
            &self.update(),
            staging,
            self.running(BUILD - 1),
            &self.policy,
        )
    }

    /// Why the app could not be downloaded. Nothing of it may stay.
    fn refused_download(&self) -> UpdateError {
        let tmp = TempDir::new().unwrap();
        let staging = tmp.path().join("staging");
        let err = self.download(&staging).expect_err("the download must fail");
        assert!(
            !staging.exists() || fs::read_dir(&staging).unwrap().next().is_none(),
            "a failed download must leave nothing"
        );
        err
    }
}

/// An app of 10 bytes that nobody downloads.
fn unread_app(channel: UpdateChannel) -> impl FnOnce(&str) -> Vec<u8> {
    move |url| manifest(channel, Some((url, 10, &"a".repeat(64))))
}

#[test]
fn good_manifest_verifies_downloads_and_sends_minimal_user_agent() {
    let payload = b"fake-macos-zip-payload-v2";
    let feed = Feed::with_app(payload, MockResponse::Ok(payload.to_vec()));
    let update = feed.update();
    assert_eq!(update.version, "0.2.0-nightly.20261221");
    assert_eq!(update.build, BUILD);

    let staging = TempDir::new().unwrap();
    let staged = feed.download(staging.path()).unwrap();
    assert_eq!(staged.size, payload.len() as u64);
    assert_eq!(staged.sha256, sha256_hex(payload));
    assert_eq!(fs::read(&staged.asset_path).unwrap(), payload);

    // A second download reuses the verified file.
    let downloads = || {
        let requests = feed.server.requests.lock().unwrap();
        requests.iter().filter(|(p, _)| p.ends_with(".zip")).count()
    };
    let again = feed.download(staging.path()).unwrap();
    assert_eq!(again.asset_path, staged.asset_path);
    assert_eq!(downloads(), 1);

    // The requests say Onset/<version> and nothing that names the user.
    for (_, headers) in feed.server.requests.lock().unwrap().iter() {
        assert_eq!(
            headers.get("user-agent").map(String::as_str),
            Some("Onset/0.1.0")
        );
        assert!(!headers.contains_key("cookie"));
    }
}

/// `file:///C:/...` on Windows, where a path is not simply what follows `file://`.
fn file_url(path: &Path) -> String {
    Url::from_file_path(path)
        .expect("absolute path")
        .to_string()
}

#[test]
fn rejects_a_manifest_that_its_signature_does_not_fit() {
    type Tamper = fn(&mut Vec<u8>, String) -> String;
    let another_key: Tamper = |manifest, _| {
        let (other, _) = generate_keypair().unwrap();
        encode_signature(&sign_bytes(&other, manifest))
    };
    let changed_byte: Tamper = |manifest, signature| {
        let digit = manifest.iter().position(|&b| b == b'2').unwrap();
        manifest[digit] = b'3';
        signature
    };
    let no_signature: Tamper = |_, _| "not-valid-base64!!!".to_owned();
    for tamper in [another_key, changed_byte, no_signature] {
        let nightly = UpdateChannel::Nightly;
        let feed = Feed::signed(nightly, unread_app(nightly), MockResponse::NotFound, tamper);
        assert_eq!(feed.check(BUILD - 1), Err(UpdateError::InvalidSignature));
    }
}

#[test]
fn older_and_equal_builds_return_up_to_date() {
    let stable = UpdateChannel::Stable;
    let feed = Feed::new(stable, unread_app(stable), MockResponse::NotFound);
    assert_eq!(feed.check(BUILD), Ok(CheckOutcome::UpToDate));
    assert_eq!(feed.check(BUILD + 70), Ok(CheckOutcome::UpToDate));
}

#[test]
fn missing_platform_in_assets_is_not_an_error() {
    let nightly = UpdateChannel::Nightly;
    let feed = Feed::new(nightly, |_| manifest(nightly, None), MockResponse::NotFound);
    assert!(matches!(
        feed.check(BUILD - 1),
        Ok(CheckOutcome::NoAssetForPlatform { build: BUILD, .. })
    ));
}

#[test]
fn unknown_future_schema_returns_unsupported_schema_without_crashing() {
    // Schema 2 leaves out the fields of version 1 and has new ones.
    let future = serde_json::json!({ "schema": 2, "future_payload": [1, 2, 3] });
    let feed = Feed::new(
        UpdateChannel::Stable,
        |_| future.to_string().into_bytes(),
        MockResponse::NotFound,
    );
    assert_eq!(
        feed.check(BUILD - 1),
        Ok(CheckOutcome::UnsupportedSchema {
            schema: 2,
            releases_url: REPO_RELEASES_URL.to_owned(),
        })
    );
}

#[test]
fn rejects_channel_mismatch_even_with_valid_signature() {
    let feed = Feed::new(
        UpdateChannel::Stable,
        unread_app(UpdateChannel::Nightly),
        MockResponse::NotFound,
    );
    assert_eq!(
        feed.check(BUILD - 1),
        Err(UpdateError::ChannelMismatch {
            expected: UpdateChannel::Stable,
            found: UpdateChannel::Nightly,
        })
    );
}

#[test]
fn rejects_wrong_size_and_leaves_no_staged_file() {
    let payload = b"actual-bytes-length-21";
    let nightly = UpdateChannel::Nightly;
    let feed = Feed::new(
        nightly,
        |url| manifest(nightly, Some((url, 999, &sha256_hex(payload)))),
        MockResponse::Ok(payload.to_vec()),
    );
    assert!(matches!(
        feed.refused_download(),
        UpdateError::SizeMismatch { expected: 999, .. }
    ));
}

#[test]
fn rejects_wrong_sha256_and_leaves_no_staged_file() {
    let feed = Feed::with_app(
        b"good-size-right-hash",
        MockResponse::Ok(b"good-size-wrong-hash".to_vec()),
    );
    assert!(matches!(
        feed.refused_download(),
        UpdateError::Sha256Mismatch { .. }
    ));
}

#[test]
fn rejects_asset_url_outside_allowed_prefix_and_never_loosens_prefix_with_compiled_in_key() {
    let evil_url = "https://github.com/other-user/onset/releases/download/v1/Onset.zip";
    let stable = UpdateChannel::Stable;
    let feed = Feed::new(
        stable,
        |_| manifest(stable, Some((evil_url, 100, &"a".repeat(64)))),
        MockResponse::NotFound,
    );
    assert!(matches!(
        feed.check(BUILD - 1),
        Err(UpdateError::DisallowedAssetUrl(_))
    ));

    let base_url = "http://127.0.0.1:8080".to_owned();
    // Even when a local feed override is passed to the production policy (compiled-in key),
    // the allowed asset URL prefix stays strictly pinned to GitHub steven-3/onset.
    let prod_override = UpdatePolicy::production_with_feed_override(Some(base_url.clone()))
        .expect("loopback feed override is accepted");
    assert!(
        prod_override
            .validate_asset_url(&format!("{base_url}/Onset.zip"))
            .is_err(),
        "compiled-in key must never loosen the asset URL prefix"
    );
    assert!(
        prod_override
            .validate_asset_url(
                "https://github.com/steven-3/onset/releases/download/nightly/Onset.zip"
            )
            .is_ok()
    );
}

#[test]
fn rejects_truncated_download() {
    let full = b"0123456789abcdef0123456789abcdef";
    let cut = MockResponse::Truncated {
        body: full[..10].to_vec(),
        declared_length: full.len() as u64,
    };
    assert!(matches!(
        Feed::with_app(full, cut).refused_download(),
        UpdateError::TruncatedDownload { .. }
    ));
}

#[test]
fn rejects_redirect_to_another_host_on_asset() {
    // Another port of this computer counts as another host.
    let payload = b"should-never-be-downloaded";
    let (_other, other_base) = start_server_with(|_| {
        HashMap::from([("/steal.zip".to_owned(), MockResponse::Ok(payload.to_vec()))])
    });
    let away = MockResponse::Redirect {
        status: 302,
        location: format!("{other_base}/steal.zip"),
    };
    assert!(matches!(
        Feed::with_app(payload, away).refused_download(),
        UpdateError::RedirectDisallowed { .. }
    ));
}

#[test]
fn allows_github_release_cdn_redirects_and_rejects_downgrade_or_other_hosts() {
    use crate::check::is_allowed_redirect;

    let gh_latest = "https://github.com/steven-3/onset/releases/latest/download/onset-stable.json";
    let gh_asset =
        "https://github.com/steven-3/onset/releases/download/v0.2.0/Onset-0.2.0-mac-arm64.zip";

    assert!(is_allowed_redirect(
        gh_latest,
        "https://github.com/steven-3/onset/releases/download/v0.2.0/onset-stable.json"
    ));
    assert!(is_allowed_redirect(
        gh_asset,
        "https://objects.githubusercontent.com/github-production-release-asset-123/asset"
    ));
    assert!(is_allowed_redirect(
        gh_asset,
        "https://release-assets.githubusercontent.com/github-production-release-asset-123/asset"
    ));
    assert!(!is_allowed_redirect(
        gh_asset,
        "http://objects.githubusercontent.com/downgrade"
    ));
    assert!(!is_allowed_redirect(
        gh_asset,
        "https://github.com/other/onset/releases/download/v0.2.0/Onset.zip"
    ));
    assert!(!is_allowed_redirect(
        gh_asset,
        "https://evil.example/Onset.zip"
    ));
}

#[test]
fn feed_override_rejects_userinfo_and_lookalike_hosts_and_accepts_loopback_and_file() {
    let rejected = [
        "http://127.0.0.1:80@evil.example",
        "http://127.0.0.1@evil.example/feed",
        "http://user:pass@127.0.0.1:8080",
        "http://@127.0.0.1:8080",
        "http://127.0.0.1.evil.example:8080",
        "http://localhost.evil.example:8080",
        "https://127.0.0.1:8080",
        "https://evil.example/feed",
        "http://127.0.0.1:8080?x=1",
        "http://127.0.0.1:8080#frag",
        "file://evil.example/share/feed",
        "http://127.0.0.1:8080/../other",
    ];
    for candidate in rejected {
        assert!(
            UpdatePolicy::production_with_feed_override(Some(candidate.to_owned())).is_err(),
            "feed override '{candidate}' must be rejected"
        );
    }

    let accepted = [
        "http://127.0.0.1:8080".to_owned(),
        "http://[::1]:8080".to_owned(),
        "http://localhost:8080".to_owned(),
        file_url(&std::env::temp_dir().join("onset-feed")),
    ];
    for candidate in accepted {
        let policy = UpdatePolicy::production_with_feed_override(Some(candidate.clone()))
            .unwrap_or_else(|err| panic!("feed override '{candidate}' should be accepted: {err}"));
        assert_eq!(policy.allowed_asset_prefix(), ALLOWED_ASSET_URL_PREFIX);
    }
}

#[test]
fn rejects_path_traversal_userinfo_and_ports_in_asset_urls_and_redirects() {
    use crate::check::is_allowed_redirect;

    let prod = UpdatePolicy::production_with_feed_override(None).unwrap();
    let bad_asset_urls = [
        "https://github.com/steven-3/onset/releases/../../other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/../../other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/%2e%2e/%2e%2e/other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/%2E%2E/other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/%252e%252e/other/repo/x",
        "https://user@github.com/steven-3/onset/releases/download/v1/Onset.zip",
        "https://@github.com/steven-3/onset/releases/download/v1/Onset.zip",
        "https://github.com:443/steven-3/onset/releases/download/v1/Onset.zip",
        "https://github.com:8443/steven-3/onset/releases/download/v1/Onset.zip",
        "https://github.com/steven-3/onset//releases/download/v1/Onset.zip",
        "https://github.com/steven-3/onset/releases/download/v1/Onset.zip?foo=bar",
        "https://github.com/steven-3/onset/releases/download/v1/Onset.zip#frag",
        "https://github.com/steven-3/onset/releases/download/v1/",
    ];
    for url in bad_asset_urls {
        assert!(
            prod.validate_asset_url(url).is_err(),
            "asset URL '{url}' must be rejected"
        );
    }

    let gh_latest = "https://github.com/steven-3/onset/releases/latest/download/onset-stable.json";
    let bad_redirects = [
        "https://github.com/steven-3/onset/releases/../../other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/%2e%2e/%2e%2e/other/repo/x",
        "https://github.com/steven-3/onset/releases/download/v1/%2E%2E/other/repo/x",
        "https://user@github.com/steven-3/onset/releases/download/v1/onset-stable.json",
        "https://github.com:443/steven-3/onset/releases/download/v1/onset-stable.json",
        "https://objects.githubusercontent.com:443/github-production-release-asset/asset",
        "https://objects.githubusercontent.com/a/../b",
        "https://objects.githubusercontent.com/a/%2e%2e/b",
        "https://user@objects.githubusercontent.com/asset",
    ];
    for target in bad_redirects {
        assert!(
            !is_allowed_redirect(gh_latest, target),
            "redirect target '{target}' must be rejected"
        );
    }

    // Live redirect with raw and percent-encoded path traversal must be rejected too.
    for location in [
        "/releases/../../other/repo/x",
        "/releases/%2e%2e/%2e%2e/other/repo/x",
    ] {
        let (_signing, verifying) = generate_keypair().unwrap();
        let loc = location.to_owned();
        let (_srv, base_url) = start_server_with(move |_| {
            HashMap::from([(
                "/onset-nightly.json".to_owned(),
                MockResponse::Redirect {
                    status: 302,
                    location: loc,
                },
            )])
        });
        let policy = UpdatePolicy::for_test(
            verifying,
            base_url.clone(),
            format!("{base_url}/downloads/"),
        );
        let err = check_for_update_with_policy(
            UpdateChannel::Nightly,
            current_build(202612210000, BuildChannel::Nightly),
            "macos-arm64",
            &policy,
        )
        .expect_err("traversal redirect must fail");
        assert!(matches!(err, UpdateError::RedirectDisallowed { .. }));
    }
}

#[test]
fn asset_download_completes_when_dripped_slower_than_per_read_timeout() {
    let chunks: Vec<Vec<u8>> = (0..6).map(|i| vec![b'a' + i; 4096]).collect();
    let full = chunks.concat();
    let delay = Duration::from_millis(250);
    let mut feed = Feed::with_app(&full, MockResponse::SlowDrip { chunks, delay });
    // Total transfer time (~1.5 s) exceeds the per-read timeout (1 s), so that one does not count
    // for the whole. A busy machine may hold up one chunk by 750 ms.
    feed.policy = feed
        .policy
        .with_asset_per_read_timeout(Duration::from_secs(1));

    let staging = TempDir::new().unwrap();
    let start = Instant::now();
    let staged = feed.download(staging.path()).unwrap();
    assert!(
        start.elapsed() >= Duration::from_secs(1),
        "test must span longer than the per-read timeout"
    );
    assert_eq!(fs::read(&staged.asset_path).unwrap(), full);
}

/// The app is far larger than anything a test downloads, so a limit on all of it shows here only.
#[test]
fn the_app_has_no_limit_on_the_whole_download() {
    let agent = build_asset_agent("0.0.0", RequestTimeouts::default());
    let limits = agent.config().timeouts();
    assert_eq!(limits.global, None);
    assert_eq!(limits.per_call, None);
    assert_eq!(limits.recv_body, None);
}

#[test]
fn asset_download_cuts_off_stalled_server() {
    let full = b"0123456789abcdef0123456789abcdef";
    let stalled = MockResponse::Stalled {
        initial: full[..4].to_vec(),
        declared_length: full.len() as u64,
        stall_for: Duration::from_secs(3),
    };
    let mut feed = Feed::with_app(full, stalled);
    feed.policy = feed
        .policy
        .with_asset_per_read_timeout(Duration::from_millis(150));

    let start = Instant::now();
    let err = feed.refused_download();
    let elapsed = start.elapsed();
    assert!(
        matches!(err, UpdateError::Network(ref msg) if msg.contains("stalled")),
        "expected stalled Network error, got {err:?}"
    );
    assert!(
        elapsed < Duration::from_millis(1500),
        "stalled download took too long to abort: {elapsed:?}"
    );
}

#[test]
fn verify_staged_catches_tampered_byte_size_change_and_symlink() {
    let (signing, verifying) = generate_keypair().unwrap();
    let dir = TempDir::new().unwrap();
    let feed_dir = dir.path().join("feed");
    let staging = dir.path().join("staging");
    fs::create_dir_all(&feed_dir).unwrap();

    let payload = b"staged-installer-bytes-for-pre-apply-check".to_vec();
    let sha = sha256_hex(&payload);
    let asset_name = "Onset-Setup-0.2.0.exe";
    fs::write(feed_dir.join(asset_name), &payload).unwrap();

    let feed_url = file_url(&feed_dir);
    let asset_url = format!("{feed_url}/{asset_name}");
    let manifest = build_manifest_json(
        "stable",
        "0.2.0",
        202612220000,
        Some((&asset_url, payload.len() as u64, &sha)),
    );
    let sig = encode_signature(&sign_bytes(&signing, &manifest));
    fs::write(feed_dir.join("onset-stable.json"), &manifest).unwrap();
    fs::write(feed_dir.join("onset-stable.json.sig"), sig).unwrap();

    let policy = UpdatePolicy::for_test(verifying, feed_url.clone(), format!("{feed_url}/"));
    let current = current_build(202612210000, BuildChannel::Stable);
    let CheckOutcome::Available(update) =
        check_for_update_with_policy(UpdateChannel::Stable, current, "macos-arm64", &policy)
            .unwrap()
    else {
        panic!("expected Available");
    };
    let staged = download_update_with_policy(&update, &staging, current, &policy).unwrap();

    // Freshly staged file verifies cleanly without any network call.
    verify_staged(&staged).expect("untouched staged file must verify");

    // Flip one byte in place (same size, wrong SHA-256).
    let mut tampered = payload.clone();
    tampered[0] ^= 0xff;
    fs::write(&staged.asset_path, &tampered).unwrap();
    let err = verify_staged(&staged).expect_err("single flipped byte must fail verify_staged");
    assert!(matches!(err, UpdateError::Sha256Mismatch { .. }));

    // Append a byte (wrong size).
    let mut longer = payload.clone();
    longer.push(b'!');
    fs::write(&staged.asset_path, &longer).unwrap();
    let err = verify_staged(&staged).expect_err("size change must fail verify_staged");
    assert!(matches!(err, UpdateError::SizeMismatch { .. }));

    // Replace with a symlink to a file with the original bytes -> must fail regular-file check.
    #[cfg(unix)]
    {
        let decoy = dir.path().join("decoy.exe");
        fs::write(&decoy, &payload).unwrap();
        fs::remove_file(&staged.asset_path).unwrap();
        std::os::unix::fs::symlink(&decoy, &staged.asset_path).unwrap();
        let err = verify_staged(&staged).expect_err("symlink staged file must be rejected");
        assert!(matches!(err, UpdateError::Io(_)));
    }
}

fn start_server_with(
    build_routes: impl FnOnce(&str) -> HashMap<String, MockResponse>,
) -> (MockServer, String) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    listener.set_nonblocking(true).expect("nonblocking");
    let addr = listener.local_addr().expect("local addr");
    let base_url = format!("http://{addr}");
    let routes = build_routes(&base_url);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let reqs_clone = Arc::clone(&requests);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop);

    let handle = thread::spawn(move || {
        while !stop_clone.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut buf = [0u8; 8192];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let mut lines = raw.lines();
                    let first = lines.next().unwrap_or("");
                    let path = first.split_whitespace().nth(1).unwrap_or("/").to_owned();
                    let mut headers = HashMap::new();
                    for line in lines {
                        if line.is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                        }
                    }
                    reqs_clone.lock().unwrap().push((path.clone(), headers));

                    let response = routes.get(&path).cloned().unwrap_or(MockResponse::NotFound);
                    match response {
                        MockResponse::Ok(body) => {
                            let len = body.len();
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&body);
                        }
                        MockResponse::Truncated {
                            body,
                            declared_length,
                        } => {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {declared_length}\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&body);
                        }
                        MockResponse::SlowDrip { chunks, delay } => {
                            let total: usize = chunks.iter().map(Vec::len).sum();
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.flush();
                            for chunk in chunks {
                                if stop_clone.load(Ordering::SeqCst) {
                                    break;
                                }
                                thread::sleep(delay);
                                if stream.write_all(&chunk).is_err() {
                                    break;
                                }
                                let _ = stream.flush();
                            }
                        }
                        MockResponse::Stalled {
                            initial,
                            declared_length,
                            stall_for,
                        } => {
                            let head = format!(
                                "HTTP/1.1 200 OK\r\nContent-Length: {declared_length}\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(head.as_bytes());
                            let _ = stream.write_all(&initial);
                            let _ = stream.flush();
                            let deadline = Instant::now() + stall_for;
                            while Instant::now() < deadline && !stop_clone.load(Ordering::SeqCst) {
                                thread::sleep(Duration::from_millis(20));
                            }
                        }
                        MockResponse::Redirect { status, location } => {
                            let head = format!(
                                "HTTP/1.1 {status} Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            );
                            let _ = stream.write_all(head.as_bytes());
                        }
                        MockResponse::NotFound => {
                            let _ = stream.write_all(
                                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                            );
                        }
                    }
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (
        MockServer {
            requests,
            stop,
            handle: Some(handle),
        },
        base_url,
    )
}

// Failure modes covered: the installer of the update that now runs stays for ever; a download that
// a quit cut short stays for ever; a newer update already downloaded is thrown away and fetched
// again; files the updater did not make are deleted.
#[test]
fn stale_staged_files_go_and_a_newer_update_stays() {
    let dir = TempDir::new().unwrap();
    let staging = dir.path().join("staging");
    fs::create_dir_all(staging.join("202612010000-folder")).unwrap();
    for name in [
        "202612010000-Onset-Setup-0.1.0.exe",
        "202612150000-Onset-Setup-0.2.0.exe",
        "202612200000-Onset-Setup-0.3.0.exe",
        "202612200000-Onset-Setup-0.3.0.exe.part.4711.0",
        "notes.txt",
    ] {
        fs::write(staging.join(name), name).unwrap();
    }

    remove_stale_staged_files(&staging, current_build(202612150000, BuildChannel::Stable));
    // A folder that is not there is not an error.
    remove_stale_staged_files(
        &dir.path().join("none"),
        current_build(202612150000, BuildChannel::Stable),
    );

    let mut left: Vec<String> = fs::read_dir(&staging)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(
        left,
        [
            "202612010000-folder",
            "202612200000-Onset-Setup-0.3.0.exe",
            "notes.txt"
        ]
    );
}

/// Answers HTTPS on this computer with a certificate that nothing on it trusts.
fn untrusted_https_server() -> String {
    let made = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(made.signing_key.serialize_der());
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![made.cert.der().clone()], key.into())
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let config = Arc::new(config);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut tls = rustls::ServerConnection::new(Arc::clone(&config)).unwrap();
            while tls.is_handshaking() && tls.complete_io(&mut stream).is_ok() {}
        }
    });
    format!("https://localhost:{port}/file")
}

#[test]
fn both_requests_trust_what_the_system_trusts_and_say_when_it_does_not() {
    let url = untrusted_https_server();
    for agent in [
        build_manifest_agent("1.2.3", RequestTimeouts::default()),
        build_asset_agent("1.2.3", RequestTimeouts::default()),
    ] {
        assert!(matches!(
            agent.config().tls_config().root_certs(),
            ureq::tls::RootCerts::PlatformVerifier
        ));
        assert_eq!(
            get_following_allowed_redirects(&agent, &url).unwrap_err(),
            UpdateError::Network(inflect_core::copy::NET_NOT_TRUSTED.to_owned())
        );
    }
}

#[test]
fn an_answer_that_is_an_error_is_not_called_a_missing_network() {
    let (_signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|_| HashMap::new());
    let policy = UpdatePolicy::for_test(verifying, base_url.clone(), format!("{base_url}/"));
    let err = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612210000, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .unwrap_err();
    assert_eq!(
        err,
        UpdateError::Network(inflect_core::copy::net_refused(404))
    );
}
