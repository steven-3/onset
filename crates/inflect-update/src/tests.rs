use crate::{
    ALLOWED_ASSET_URL_PREFIX, CheckOutcome, RELEASE_PUBLIC_KEY_B64, REPO_RELEASES_URL, UpdateError,
    UpdatePolicy, check_for_update_with_policy, decode_verifying_key, download_update_with_policy,
    encode_signature, generate_keypair, sign_bytes,
};
use inflect_core::{BuildChannel, BuildInfo, UpdateChannel};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;
use tempfile::TempDir;

#[derive(Clone)]
enum MockResponse {
    Ok {
        body: Vec<u8>,
        content_length: Option<u64>,
    },
    Truncated {
        body: Vec<u8>,
        declared_length: u64,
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
    stop_tx: std::sync::mpsc::Sender<()>,
    handle: Option<thread::JoinHandle<()>>,
}

impl Drop for MockServer {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(());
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

#[test]
fn compiled_in_public_key_is_valid_ed25519_key() {
    let key = decode_verifying_key(RELEASE_PUBLIC_KEY_B64).expect("valid compiled-in key");
    assert_eq!(key.as_bytes().len(), 32);
}

#[test]
fn good_manifest_verifies_downloads_and_sends_minimal_user_agent() {
    let (signing, verifying) = generate_keypair().expect("keygen");
    let payload = b"fake-macos-zip-payload-v2".to_vec();
    let payload_sha = sha256_hex(&payload);
    let tmp = TempDir::new().unwrap();
    let staging = tmp.path().join("staging");

    let (server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/Onset-0.2.0-nightly.20261221-mac-arm64.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, payload.len() as u64, &payload_sha)),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
            (
                "/downloads/Onset-0.2.0-nightly.20261221-mac-arm64.zip".to_owned(),
                MockResponse::Ok {
                    body: payload.clone(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let current = current_build(202612211000, BuildChannel::Nightly);
    let outcome =
        check_for_update_with_policy(UpdateChannel::Nightly, current, "macos-arm64", &policy)
            .expect("check should succeed");

    let available = match outcome {
        CheckOutcome::Available(u) => u,
        other => panic!("expected Available, got {other:?}"),
    };
    assert_eq!(available.version, "0.2.0-nightly.20261221");
    assert_eq!(available.build, 202612212230);

    let staged = download_update_with_policy(&available, &staging, current, &policy)
        .expect("download should succeed");
    assert_eq!(staged.size, payload.len() as u64);
    assert_eq!(staged.sha256, payload_sha);
    assert_eq!(fs::read(&staged.asset_path).unwrap(), payload);

    // Idempotent second download reuses the verified staged artifact.
    let staged_again = download_update_with_policy(&available, &staging, current, &policy)
        .expect("idempotent download");
    assert_eq!(staged_again.asset_path, staged.asset_path);

    // Check minimal User-Agent: Onset/<version> and nothing identifying.
    let seen = server.requests.lock().unwrap();
    assert!(!seen.is_empty());
    for (_, headers) in seen.iter() {
        assert_eq!(
            headers.get("user-agent").map(String::as_str),
            Some("Onset/0.1.0")
        );
        assert!(!headers.contains_key("cookie"));
    }
}

#[test]
fn file_feed_works_offline() {
    let (signing, verifying) = generate_keypair().expect("keygen");
    let dir = TempDir::new().unwrap();
    let feed_dir = dir.path().join("feed");
    let staging = dir.path().join("staging");
    fs::create_dir_all(&feed_dir).unwrap();

    let payload = b"file-feed-zip-bytes".to_vec();
    let sha = sha256_hex(&payload);
    let asset_name = "Onset-0.2.0-mac-arm64.zip";
    fs::write(feed_dir.join(asset_name), &payload).unwrap();

    let feed_url = format!("file://{}", feed_dir.display());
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
    assert_eq!(fs::read(&staged.asset_path).unwrap(), payload);
}

#[test]
fn rejects_wrong_signature() {
    let (_signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, 10, &"a".repeat(64))),
        );
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: b"not-valid-base64!!!".to_vec(),
                    content_length: None,
                },
            ),
        ])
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
    .expect_err("wrong signature must fail");
    assert!(matches!(err, UpdateError::InvalidSignature));
}

#[test]
fn rejects_signature_from_another_key() {
    let (other_signing, _) = generate_keypair().unwrap();
    let (_, expected_verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, 10, &"a".repeat(64))),
        );
        let sig = encode_signature(&sign_bytes(&other_signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        expected_verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let err = check_for_update_with_policy(
        UpdateChannel::Nightly,
        current_build(202612210000, BuildChannel::Nightly),
        "macos-arm64",
        &policy,
    )
    .expect_err("other key signature must fail");
    assert!(matches!(err, UpdateError::InvalidSignature));
}

#[test]
fn rejects_manifest_with_single_changed_byte() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, 10, &"a".repeat(64))),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        let mut tampered = manifest;
        let idx = tampered
            .iter()
            .position(|&b| b == b'2')
            .expect("contains digit 2");
        tampered[idx] = b'3';
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: tampered,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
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
    .expect_err("changed byte must fail signature check");
    assert!(matches!(err, UpdateError::InvalidSignature));
}

#[test]
fn older_and_equal_builds_return_up_to_date() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "stable",
            "0.2.0",
            202612212230,
            Some((&asset_url, 10, &"a".repeat(64))),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-stable.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-stable.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );

    // Equal build -> up to date
    let equal = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612212230, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .unwrap();
    assert_eq!(equal, CheckOutcome::UpToDate);

    // Older build in manifest (running build is newer) -> up to date
    let older = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612212300, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .unwrap();
    assert_eq!(older, CheckOutcome::UpToDate);
}

#[test]
fn missing_platform_in_assets_is_not_an_error() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|_| {
        let manifest = build_manifest_json("nightly", "0.2.0-nightly.20261221", 202612212230, None);
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(verifying, base_url, ALLOWED_ASSET_URL_PREFIX.to_owned());
    let outcome = check_for_update_with_policy(
        UpdateChannel::Nightly,
        current_build(202612210000, BuildChannel::Nightly),
        "macos-arm64",
        &policy,
    )
    .expect("missing platform must not error");
    assert!(matches!(
        outcome,
        CheckOutcome::NoAssetForPlatform {
            build: 202612212230,
            ..
        }
    ));
}

#[test]
fn unknown_future_schema_returns_unsupported_schema_without_crashing() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|_| {
        // Schema 2 intentionally omits v1 fields and invents new ones.
        let manifest = serde_json::to_vec(&serde_json::json!({
            "schema": 2,
            "future_payload": [1, 2, 3]
        }))
        .unwrap();
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-stable.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-stable.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(verifying, base_url, ALLOWED_ASSET_URL_PREFIX.to_owned());
    let outcome = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612210000, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .expect("unknown schema must return UnsupportedSchema, not error");
    assert_eq!(
        outcome,
        CheckOutcome::UnsupportedSchema {
            schema: 2,
            releases_url: REPO_RELEASES_URL.to_owned(),
        }
    );
}

#[test]
fn rejects_channel_mismatch_even_with_valid_signature() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        // Signed manifest says nightly, served at stable feed path.
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, 10, &"a".repeat(64))),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-stable.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-stable.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let err = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612210000, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .expect_err("channel mismatch must fail");
    assert!(matches!(
        err,
        UpdateError::ChannelMismatch {
            expected: UpdateChannel::Stable,
            found: UpdateChannel::Nightly,
        }
    ));
}

#[test]
fn rejects_wrong_size_and_leaves_no_staged_file() {
    let (signing, verifying) = generate_keypair().unwrap();
    let payload = b"actual-bytes-length-21".to_vec();
    let sha = sha256_hex(&payload);
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        // Manifest claims 999 bytes, server sends 22 bytes with Content-Length: 22.
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, 999, &sha)),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
            (
                "/downloads/app.zip".to_owned(),
                MockResponse::Ok {
                    body: payload.clone(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let current = current_build(202612210000, BuildChannel::Nightly);
    let CheckOutcome::Available(update) =
        check_for_update_with_policy(UpdateChannel::Nightly, current, "macos-arm64", &policy)
            .unwrap()
    else {
        panic!("expected Available");
    };

    let tmp = TempDir::new().unwrap();
    let staging = tmp.path().join("staging");
    let err = download_update_with_policy(&update, &staging, current, &policy)
        .expect_err("wrong size must fail");
    assert!(matches!(
        err,
        UpdateError::SizeMismatch { expected: 999, .. }
    ));
    assert!(
        !staging.exists() || fs::read_dir(&staging).unwrap().next().is_none(),
        "failed download must leave no staged files"
    );
}

#[test]
fn rejects_wrong_sha256_and_leaves_no_staged_file() {
    let (signing, verifying) = generate_keypair().unwrap();
    let payload = b"good-size-wrong-hash".to_vec();
    let wrong_sha = "0".repeat(64);
    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, payload.len() as u64, &wrong_sha)),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
            (
                "/downloads/app.zip".to_owned(),
                MockResponse::Ok {
                    body: payload.clone(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let current = current_build(202612210000, BuildChannel::Nightly);
    let CheckOutcome::Available(update) =
        check_for_update_with_policy(UpdateChannel::Nightly, current, "macos-arm64", &policy)
            .unwrap()
    else {
        panic!("expected Available");
    };

    let tmp = TempDir::new().unwrap();
    let staging = tmp.path().join("staging");
    let err = download_update_with_policy(&update, &staging, current, &policy)
        .expect_err("wrong sha256 must fail");
    assert!(matches!(err, UpdateError::Sha256Mismatch { .. }));
    assert!(
        !staging.exists() || fs::read_dir(&staging).unwrap().next().is_none(),
        "failed sha256 download must leave no staged files"
    );
}

#[test]
fn rejects_asset_url_outside_allowed_prefix_and_never_loosens_prefix_with_compiled_in_key() {
    let (signing, verifying) = generate_keypair().unwrap();
    let (_server, base_url) = start_server_with(|_| {
        let evil_url = "https://github.com/other-user/onset/releases/download/v1/Onset.zip";
        let manifest = build_manifest_json(
            "stable",
            "0.2.0",
            202612212230,
            Some((evil_url, 100, &"a".repeat(64))),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-stable.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-stable.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        ALLOWED_ASSET_URL_PREFIX.to_owned(),
    );
    let err = check_for_update_with_policy(
        UpdateChannel::Stable,
        current_build(202612210000, BuildChannel::Stable),
        "macos-arm64",
        &policy,
    )
    .expect_err("disallowed asset URL must fail");
    assert!(matches!(err, UpdateError::DisallowedAssetUrl(_)));

    // Even when a local feed override is passed to the production policy (compiled-in key),
    // the allowed asset URL prefix stays strictly pinned to GitHub steven-3/onset.
    let prod_override = UpdatePolicy::production_with_feed_override(Some(base_url.clone()))
        .expect("loopback feed override is accepted");
    assert_eq!(
        prod_override.allowed_asset_prefix(),
        ALLOWED_ASSET_URL_PREFIX
    );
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
    assert!(
        UpdatePolicy::production_with_feed_override(Some("https://evil.example/feed".to_owned()))
            .is_err(),
        "non-local feed override must be rejected in production policy"
    );
}

#[test]
fn rejects_truncated_download() {
    let (signing, verifying) = generate_keypair().unwrap();
    let full = b"0123456789abcdef0123456789abcdef".to_vec();
    let sha = sha256_hex(&full);
    let partial = full[..10].to_vec();

    let (_server, base_url) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, full.len() as u64, &sha)),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
            (
                "/downloads/app.zip".to_owned(),
                MockResponse::Truncated {
                    body: partial.clone(),
                    declared_length: full.len() as u64,
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        base_url.clone(),
        format!("{base_url}/downloads/"),
    );
    let current = current_build(202612210000, BuildChannel::Nightly);
    let CheckOutcome::Available(update) =
        check_for_update_with_policy(UpdateChannel::Nightly, current, "macos-arm64", &policy)
            .unwrap()
    else {
        panic!("expected Available");
    };

    let tmp = TempDir::new().unwrap();
    let staging = tmp.path().join("staging");
    let err = download_update_with_policy(&update, &staging, current, &policy)
        .expect_err("truncated download must fail");
    assert!(matches!(err, UpdateError::TruncatedDownload { .. }));
}

#[test]
fn rejects_redirect_to_another_host_on_manifest_and_asset() {
    let (signing, verifying) = generate_keypair().unwrap();

    // 1. Manifest redirects to another host.
    let (_manifest_srv, manifest_base) = start_server_with(|_| {
        HashMap::from([(
            "/onset-nightly.json".to_owned(),
            MockResponse::Redirect {
                status: 302,
                location: "https://evil.example/onset-nightly.json".to_owned(),
            },
        )])
    });
    let policy = UpdatePolicy::for_test(
        verifying,
        manifest_base.clone(),
        format!("{manifest_base}/downloads/"),
    );
    let err = check_for_update_with_policy(
        UpdateChannel::Nightly,
        current_build(202612210000, BuildChannel::Nightly),
        "macos-arm64",
        &policy,
    )
    .expect_err("redirect to another host must fail");
    assert!(matches!(err, UpdateError::RedirectDisallowed { .. }));

    // 2. Asset download redirects to another host (including a different loopback port).
    let payload = b"should-never-be-downloaded".to_vec();
    let sha = sha256_hex(&payload);
    let (_other_srv, other_base) = start_server_with(|_| {
        HashMap::from([(
            "/steal.zip".to_owned(),
            MockResponse::Ok {
                body: payload.clone(),
                content_length: None,
            },
        )])
    });
    let (_asset_srv, asset_base) = start_server_with(|base| {
        let asset_url = format!("{base}/downloads/app.zip");
        let manifest = build_manifest_json(
            "nightly",
            "0.2.0-nightly.20261221",
            202612212230,
            Some((&asset_url, payload.len() as u64, &sha)),
        );
        let sig = encode_signature(&sign_bytes(&signing, &manifest));
        HashMap::from([
            (
                "/onset-nightly.json".to_owned(),
                MockResponse::Ok {
                    body: manifest,
                    content_length: None,
                },
            ),
            (
                "/onset-nightly.json.sig".to_owned(),
                MockResponse::Ok {
                    body: sig.into_bytes(),
                    content_length: None,
                },
            ),
            (
                "/downloads/app.zip".to_owned(),
                MockResponse::Redirect {
                    status: 302,
                    location: format!("{other_base}/steal.zip"),
                },
            ),
        ])
    });

    let policy = UpdatePolicy::for_test(
        verifying,
        asset_base.clone(),
        format!("{asset_base}/downloads/"),
    );
    let current = current_build(202612210000, BuildChannel::Nightly);
    let CheckOutcome::Available(update) =
        check_for_update_with_policy(UpdateChannel::Nightly, current, "macos-arm64", &policy)
            .unwrap()
    else {
        panic!("expected Available");
    };
    let tmp = TempDir::new().unwrap();
    let err = download_update_with_policy(&update, &tmp.path().join("staging"), current, &policy)
        .expect_err("asset redirect to another host/port must fail");
    assert!(matches!(err, UpdateError::RedirectDisallowed { .. }));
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
    let (stop_tx, stop_rx) = std::sync::mpsc::channel();

    let handle = thread::spawn(move || {
        loop {
            if stop_rx.try_recv().is_ok() {
                break;
            }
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
                        MockResponse::Ok {
                            body,
                            content_length,
                        } => {
                            let len = content_length.unwrap_or(body.len() as u64);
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
                    thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    (
        MockServer {
            requests,
            stop_tx,
            handle: Some(handle),
        },
        base_url,
    )
}
