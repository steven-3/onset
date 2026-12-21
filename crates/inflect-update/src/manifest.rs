use crate::{REPO_RELEASES_URL, Result, UpdateError};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use inflect_core::UpdateChannel;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const SUPPORTED_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub channel: UpdateChannel,
    pub version: String,
    pub build: u64,
    pub commit: String,
    pub published: String,
    pub notes_url: String,
    #[serde(default)]
    pub min_os: BTreeMap<String, String>,
    #[serde(default)]
    pub assets: BTreeMap<String, Asset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Deserialize)]
struct SchemaProbe {
    schema: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifiedManifest {
    V1(Manifest),
    UnsupportedSchema { schema: u32, releases_url: String },
}

pub fn generate_keypair() -> Result<(SigningKey, VerifyingKey)> {
    let mut seed = [0u8; 32];
    getrandom::getrandom(&mut seed)
        .map_err(|err| UpdateError::Io(format!("generate random signing seed: {err}")))?;
    let signing = SigningKey::from_bytes(&seed);
    let verifying = signing.verifying_key();
    Ok((signing, verifying))
}

pub fn encode_signing_key(key: &SigningKey) -> String {
    BASE64.encode(key.to_bytes())
}

pub fn decode_signing_key(b64: &str) -> Result<SigningKey> {
    let bytes = BASE64
        .decode(b64.trim())
        .map_err(|err| UpdateError::Io(format!("invalid base64 signing key: {err}")))?;
    let seed: [u8; 32] = bytes
        .try_into()
        .map_err(|_| UpdateError::Io("signing key must decode to exactly 32 bytes".to_owned()))?;
    Ok(SigningKey::from_bytes(&seed))
}

pub fn encode_verifying_key(key: &VerifyingKey) -> String {
    BASE64.encode(key.to_bytes())
}

pub fn decode_verifying_key(b64: &str) -> Result<VerifyingKey> {
    let bytes = BASE64
        .decode(b64.trim())
        .map_err(|_| UpdateError::InvalidSignature)?;
    let raw: [u8; 32] = bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidSignature)?;
    VerifyingKey::from_bytes(&raw).map_err(|_| UpdateError::InvalidSignature)
}

pub fn encode_signature(sig: &Signature) -> String {
    BASE64.encode(sig.to_bytes())
}

pub fn decode_signature(b64: &str) -> Result<Signature> {
    let bytes = BASE64
        .decode(b64.trim())
        .map_err(|_| UpdateError::InvalidSignature)?;
    let raw: [u8; 64] = bytes
        .try_into()
        .map_err(|_| UpdateError::InvalidSignature)?;
    Ok(Signature::from_bytes(&raw))
}

pub fn sign_bytes(key: &SigningKey, data: &[u8]) -> Signature {
    key.sign(data)
}

pub fn verify_bytes(key: &VerifyingKey, data: &[u8], sig_b64: &str) -> Result<()> {
    let sig = decode_signature(sig_b64)?;
    key.verify(data, &sig)
        .map_err(|_| UpdateError::InvalidSignature)
}

/// Verifies the detached Ed25519 signature over the exact manifest bytes before inspecting JSON.
/// A validly signed manifest with `schema > SUPPORTED_SCHEMA` returns `UnsupportedSchema`.
pub fn verify_manifest_bytes(
    key: &VerifyingKey,
    manifest_bytes: &[u8],
    sig_b64: &str,
) -> Result<VerifiedManifest> {
    verify_bytes(key, manifest_bytes, sig_b64)?;

    let probe: SchemaProbe = serde_json::from_slice(manifest_bytes)
        .map_err(|err| UpdateError::InvalidManifest(format!("parse schema: {err}")))?;
    if probe.schema == 0 {
        return Err(UpdateError::InvalidManifest(
            "manifest schema must be >= 1".to_owned(),
        ));
    }
    if probe.schema > SUPPORTED_SCHEMA {
        return Ok(VerifiedManifest::UnsupportedSchema {
            schema: probe.schema,
            releases_url: REPO_RELEASES_URL.to_owned(),
        });
    }

    let manifest: Manifest = serde_json::from_slice(manifest_bytes)
        .map_err(|err| UpdateError::InvalidManifest(format!("parse manifest: {err}")))?;
    if manifest.version.trim().is_empty() {
        return Err(UpdateError::InvalidManifest(
            "manifest version cannot be empty".to_owned(),
        ));
    }
    Ok(VerifiedManifest::V1(manifest))
}

pub(crate) fn validate_sha256_hex(hex: &str) -> Result<String> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpdateError::InvalidManifest(format!(
            "asset sha256 must be 64 hex characters, got '{trimmed}'"
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

pub(crate) fn extract_asset_filename(url: &str) -> Result<String> {
    let parsed =
        url::Url::parse(url).map_err(|_| UpdateError::DisallowedAssetUrl(url.to_owned()))?;
    let name = parsed
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("");
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.bytes().any(|b| b.is_ascii_control() || b == b' ')
    {
        return Err(UpdateError::DisallowedAssetUrl(url.to_owned()));
    }
    Ok(name.to_owned())
}

pub(crate) fn safe_notes_url(notes_url: &str) -> String {
    let trimmed = notes_url.trim();
    if crate::check::is_safe_repo_url(trimmed) {
        trimmed.to_owned()
    } else {
        REPO_RELEASES_URL.to_owned()
    }
}
