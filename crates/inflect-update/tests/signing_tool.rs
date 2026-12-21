use std::fs;
use std::process::Command;
use tempfile::TempDir;

#[test]
fn signing_tool_keygen_sign_and_verify_roundtrip() {
    let dir = TempDir::new().unwrap();
    let seed_path = dir.path().join("seed.b64");
    let pub_path = dir.path().join("pub.b64");
    let payload_path = dir.path().join("onset-nightly.json");
    let sig_path = dir.path().join("onset-nightly.json.sig");
    fs::write(&payload_path, br#"{"schema":1,"build":202612212230}"#).unwrap();

    let bin = env!("CARGO_BIN_EXE_onset-release-sign");

    // 1. keygen writes seed + pub key and does not echo the secret when writing to files.
    let keygen = Command::new(bin)
        .args([
            "keygen",
            "--out-seed",
            seed_path.to_str().unwrap(),
            "--out-pub",
            pub_path.to_str().unwrap(),
        ])
        .output()
        .expect("run keygen");
    assert!(
        keygen.status.success(),
        "keygen failed: {}",
        String::from_utf8_lossy(&keygen.stderr)
    );
    let seed = fs::read_to_string(&seed_path).unwrap();
    let pub_key = fs::read_to_string(&pub_path).unwrap();
    assert!(!String::from_utf8_lossy(&keygen.stdout).contains(seed.trim()));
    assert!(String::from_utf8_lossy(&keygen.stdout).contains(pub_key.trim()));

    // 2. sign via --key-file and verify via --pub-key-file.
    let sign = Command::new(bin)
        .args([
            "sign",
            payload_path.to_str().unwrap(),
            "--key-file",
            seed_path.to_str().unwrap(),
        ])
        .output()
        .expect("run sign");
    assert!(
        sign.status.success(),
        "sign failed: {}",
        String::from_utf8_lossy(&sign.stderr)
    );
    assert!(sig_path.is_file());

    let verify = Command::new(bin)
        .args([
            "verify",
            payload_path.to_str().unwrap(),
            "--pub-key-file",
            pub_path.to_str().unwrap(),
        ])
        .output()
        .expect("run verify");
    assert!(
        verify.status.success(),
        "verify failed: {}",
        String::from_utf8_lossy(&verify.stderr)
    );

    // 3. sign via ONSET_RELEASE_SIGNING_KEY env var produces identical verifiable signature.
    let sig_env = dir.path().join("env.sig");
    let sign_env = Command::new(bin)
        .env("ONSET_RELEASE_SIGNING_KEY", seed.trim())
        .args([
            "sign",
            payload_path.to_str().unwrap(),
            "--out",
            sig_env.to_str().unwrap(),
        ])
        .output()
        .expect("run sign with env");
    assert!(sign_env.status.success());

    let verify_env = Command::new(bin)
        .args([
            "verify",
            payload_path.to_str().unwrap(),
            "--sig",
            sig_env.to_str().unwrap(),
            "--pub-key",
            pub_key.trim(),
        ])
        .output()
        .expect("run verify env sig");
    assert!(verify_env.status.success());

    // 4. Verifying against the compiled-in release key must fail for this throwaway key.
    let verify_wrong = Command::new(bin)
        .args(["verify", payload_path.to_str().unwrap()])
        .output()
        .expect("run verify with default release key");
    assert!(!verify_wrong.status.success());

    // 5. Changing one byte of the file breaks verification.
    fs::write(&payload_path, br#"{"schema":1,"build":202612212231}"#).unwrap();
    let verify_tampered = Command::new(bin)
        .args([
            "verify",
            payload_path.to_str().unwrap(),
            "--pub-key-file",
            pub_path.to_str().unwrap(),
        ])
        .output()
        .expect("run verify on tampered file");
    assert!(!verify_tampered.status.success());
}
