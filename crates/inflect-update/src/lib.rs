pub mod check;
pub mod download;
pub mod manifest;

#[cfg(test)]
mod tests;

pub use check::{
    AvailableUpdate, CheckOutcome, UpdatePolicy, check_for_update, check_for_update_with_policy,
    current_platform, feed_url_for_channel,
};
pub use download::{
    StagedUpdate, download_update, download_update_with_policy, remove_stale_staged_files,
    verify_staged,
};
pub use manifest::{
    Asset, Manifest, SUPPORTED_SCHEMA, decode_signature, decode_signing_key, decode_verifying_key,
    encode_signature, encode_signing_key, encode_verifying_key, generate_keypair, sign_bytes,
    verify_bytes, verify_manifest_bytes,
};

use inflect_core::{UpdateChannel, WebFault};
use std::time::Duration;
use thiserror::Error;

/// How long after an automatic check that got its answer the next one starts. A Nightly can come out
/// several times a day. A check reads two small files, so that costs next to nothing.
pub fn check_interval(channel: UpdateChannel) -> Duration {
    const MINUTE: u64 = 60;
    Duration::from_secs(match channel {
        UpdateChannel::Nightly => 30 * MINUTE,
        UpdateChannel::Stable => 24 * 60 * MINUTE,
    })
}

/// How long after an automatic check that got no answer the app checks again by itself, when
/// `failures` in a row got none. A Mac or PC that starts without a network is not left without
/// updates for a day.
pub fn retry_delay(failures: u32) -> Duration {
    const MINUTES: [u64; 4] = [1, 5, 15, 30];
    let step = (failures.saturating_sub(1) as usize).min(MINUTES.len() - 1);
    Duration::from_secs(MINUTES[step] * 60)
}

/// Compiled-in Ed25519 release public key (base64, 32 bytes).
pub const RELEASE_PUBLIC_KEY_B64: &str = "++JAzjUaaUnlNYSut8mE/szi6sEC+Ao2q03arQZj7l0=";

pub const REPO_RELEASES_URL: &str = "https://github.com/steven-3/onset/releases";
pub const ALLOWED_ASSET_URL_PREFIX: &str = "https://github.com/steven-3/onset/releases/download/";
pub const STABLE_FEED_URL: &str =
    "https://github.com/steven-3/onset/releases/latest/download/onset-stable.json";
pub const NIGHTLY_FEED_URL: &str =
    "https://github.com/steven-3/onset/releases/download/nightly/onset-nightly.json";

/// Optional local feed override (`http://127.0.0.1:<port>` or `file:///path`) for offline tests.
/// With the compiled-in key, this never loosens `ALLOWED_ASSET_URL_PREFIX`.
pub const UPDATE_FEED_OVERRIDE_ENV: &str = "ONSET_UPDATE_FEED_URL";

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    #[error("manifest signature verification failed")]
    InvalidSignature,
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),
    #[error("manifest channel mismatch: expected {expected}, found {found}")]
    ChannelMismatch {
        expected: UpdateChannel,
        found: UpdateChannel,
    },
    #[error("disallowed asset URL: {0}")]
    DisallowedAssetUrl(String),
    #[error("disallowed redirect from {from} to {to}")]
    RedirectDisallowed { from: String, to: String },
    #[error("size mismatch: expected {expected} bytes, got {actual} bytes")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("truncated download: expected {expected} bytes, received {actual} bytes")]
    TruncatedDownload { expected: u64, actual: u64 },
    #[error("SHA-256 mismatch: expected {expected}, got {actual}")]
    Sha256Mismatch { expected: String, actual: String },
    #[error("network error: {0}")]
    Network(String),
    #[error("i/o error: {0}")]
    Io(String),
}

impl UpdateError {
    /// Why it failed, in a few words for the user. The error itself has the rest, for a log.
    pub fn reason(&self) -> &'static str {
        match self {
            Self::InvalidSignature => "the update is not signed by Onset",
            Self::InvalidManifest(_)
            | Self::ChannelMismatch { .. }
            | Self::DisallowedAssetUrl(_)
            | Self::RedirectDisallowed { .. } => "the release information is not valid",
            Self::SizeMismatch { .. }
            | Self::TruncatedDownload { .. }
            | Self::Sha256Mismatch { .. } => "the download is damaged",
            Self::Network(text) => match WebFault::of(text) {
                WebFault::NotTrusted => "a security program or a wrong clock may be in the way",
                WebFault::Refused => "GitHub answered with a fault",
                WebFault::NoAnswer => "no answer from GitHub",
            },
            Self::Io(_) => "the update could not be read or saved",
        }
    }
}

pub type Result<T> = std::result::Result<T, UpdateError>;
