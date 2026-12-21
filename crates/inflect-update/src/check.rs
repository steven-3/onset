use crate::manifest::{
    Asset, VerifiedManifest, decode_verifying_key, extract_asset_filename, safe_notes_url,
    validate_sha256_hex, verify_manifest_bytes,
};
use crate::{
    ALLOWED_ASSET_URL_PREFIX, NIGHTLY_FEED_URL, RELEASE_PUBLIC_KEY_B64, Result, STABLE_FEED_URL,
    UPDATE_FEED_OVERRIDE_ENV, UpdateError,
};
use ed25519_dalek::VerifyingKey;
use inflect_core::{BuildInfo, UpdateChannel};
use std::env;
use std::fs;
use std::io::Read as _;
use std::path::PathBuf;
use std::time::Duration;

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_SIG_BYTES: usize = 1024;
pub(crate) const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableUpdate {
    pub channel: UpdateChannel,
    pub version: String,
    pub build: u64,
    pub commit: String,
    pub published: String,
    pub notes_url: String,
    pub asset: Asset,
    pub asset_filename: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckOutcome {
    UpToDate,
    NoAssetForPlatform {
        version: String,
        build: u64,
        notes_url: String,
    },
    UnsupportedSchema {
        schema: u32,
        releases_url: String,
    },
    Available(AvailableUpdate),
}

/// Trust and transport policy for update checks and downloads.
/// Release builds can only construct the production policy pinned to `RELEASE_PUBLIC_KEY_B64`
/// and `ALLOWED_ASSET_URL_PREFIX`.
#[derive(Debug, Clone)]
pub struct UpdatePolicy {
    verifying_key: VerifyingKey,
    feed_override: Option<String>,
    allowed_asset_prefix: String,
    uses_test_key: bool,
}

impl UpdatePolicy {
    /// Production policy using the compiled-in key and strict GitHub asset prefix.
    /// Reads `ONSET_UPDATE_FEED_URL` if set, accepting only loopback HTTP or `file://`
    /// while keeping `ALLOWED_ASSET_URL_PREFIX` strictly enforced.
    pub fn production() -> Result<Self> {
        let feed_override = env::var(UPDATE_FEED_OVERRIDE_ENV)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());
        Self::production_with_feed_override(feed_override)
    }

    pub fn production_with_feed_override(feed_override: Option<String>) -> Result<Self> {
        let verifying_key = decode_verifying_key(RELEASE_PUBLIC_KEY_B64)?;
        if let Some(ref feed) = feed_override {
            validate_local_feed_override(feed)?;
        }
        Ok(Self {
            verifying_key,
            feed_override,
            allowed_asset_prefix: ALLOWED_ASSET_URL_PREFIX.to_owned(),
            uses_test_key: false,
        })
    }

    /// Test-only policy allowing a throwaway verifying key and a matching test asset prefix.
    /// Never compiled into release builds.
    #[cfg(any(test, feature = "test-keys"))]
    pub fn for_test(
        verifying_key: VerifyingKey,
        feed_base: String,
        allowed_asset_prefix: String,
    ) -> Self {
        Self {
            verifying_key,
            feed_override: Some(feed_base),
            allowed_asset_prefix,
            uses_test_key: true,
        }
    }

    pub fn verifying_key(&self) -> &VerifyingKey {
        &self.verifying_key
    }

    pub fn allowed_asset_prefix(&self) -> &str {
        &self.allowed_asset_prefix
    }

    pub fn feed_url(&self, channel: UpdateChannel) -> String {
        match &self.feed_override {
            Some(base) => {
                let trimmed = base.trim_end_matches('/');
                format!("{trimmed}/onset-{}.json", channel.as_str())
            }
            None => feed_url_for_channel(channel).to_owned(),
        }
    }

    pub fn validate_asset_url(&self, url: &str) -> Result<String> {
        let trimmed = url.trim();
        let required_prefix = if self.uses_test_key {
            self.allowed_asset_prefix.as_str()
        } else {
            ALLOWED_ASSET_URL_PREFIX
        };
        if !trimmed.starts_with(required_prefix) {
            return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
        }
        if trimmed.contains("..") {
            return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
        }
        extract_asset_filename(trimmed)
    }

    /// Resolves where to fetch the already-validated asset from.
    /// When `ONSET_UPDATE_FEED_URL` points at a local mirror with the compiled-in key, the
    /// manifest's `asset.url` has already passed `ALLOWED_ASSET_URL_PREFIX`; we fetch the
    /// same filename from that local mirror instead of contacting github.com.
    pub(crate) fn resolved_asset_fetch_url(&self, update: &AvailableUpdate) -> Result<String> {
        let filename = self.validate_asset_url(&update.asset.url)?;
        if filename != update.asset_filename {
            return Err(UpdateError::DisallowedAssetUrl(update.asset.url.clone()));
        }
        if !self.uses_test_key
            && let Some(ref base) = self.feed_override
        {
            let trimmed = base.trim_end_matches('/');
            return Ok(format!("{trimmed}/{filename}"));
        }
        Ok(update.asset.url.clone())
    }
}

pub const fn feed_url_for_channel(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::Stable => STABLE_FEED_URL,
        UpdateChannel::Nightly => NIGHTLY_FEED_URL,
    }
}

pub const fn current_platform() -> &'static str {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-arm64"
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x64"
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-arm64"
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x64"
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-arm64"
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "macos", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "x86_64"),
        all(target_os = "windows", target_arch = "aarch64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "aarch64"),
    )))]
    {
        "unknown"
    }
}

pub fn check_for_update(channel: UpdateChannel, current: BuildInfo) -> Result<CheckOutcome> {
    let policy = UpdatePolicy::production()?;
    check_for_update_with_policy(channel, current, current_platform(), &policy)
}

pub fn check_for_update_with_policy(
    channel: UpdateChannel,
    current: BuildInfo,
    platform: &str,
    policy: &UpdatePolicy,
) -> Result<CheckOutcome> {
    let manifest_url = policy.feed_url(channel);
    let sig_url = format!("{manifest_url}.sig");
    let agent = build_agent(current.version);

    let manifest_bytes = fetch_small_bytes(&agent, &manifest_url, MAX_MANIFEST_BYTES)?;
    let sig_bytes = fetch_small_bytes(&agent, &sig_url, MAX_SIG_BYTES)?;
    let sig_str = std::str::from_utf8(&sig_bytes).map_err(|_| UpdateError::InvalidSignature)?;

    let verified = verify_manifest_bytes(policy.verifying_key(), &manifest_bytes, sig_str)?;
    let manifest = match verified {
        VerifiedManifest::UnsupportedSchema {
            schema,
            releases_url,
        } => {
            return Ok(CheckOutcome::UnsupportedSchema {
                schema,
                releases_url,
            });
        }
        VerifiedManifest::V1(m) => m,
    };

    if manifest.channel != channel {
        return Err(UpdateError::ChannelMismatch {
            expected: channel,
            found: manifest.channel,
        });
    }

    if manifest.build <= current.build {
        return Ok(CheckOutcome::UpToDate);
    }

    let notes_url = safe_notes_url(&manifest.notes_url);
    let Some(mut asset) = manifest.assets.get(platform).cloned() else {
        return Ok(CheckOutcome::NoAssetForPlatform {
            version: manifest.version,
            build: manifest.build,
            notes_url,
        });
    };

    let asset_filename = policy.validate_asset_url(&asset.url)?;
    if asset.size == 0 {
        return Err(UpdateError::InvalidManifest(
            "asset size must be greater than zero".to_owned(),
        ));
    }
    asset.sha256 = validate_sha256_hex(&asset.sha256)?;

    Ok(CheckOutcome::Available(AvailableUpdate {
        channel: manifest.channel,
        version: manifest.version,
        build: manifest.build,
        commit: manifest.commit,
        published: manifest.published,
        notes_url,
        asset,
        asset_filename,
    }))
}

pub(crate) fn build_agent(version: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30)))
        .user_agent(format!("Onset/{version}"))
        .build()
        .into()
}

pub(crate) fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let raw = url.strip_prefix("file://")?;
    let path = raw.strip_prefix("localhost").unwrap_or(raw);
    Some(PathBuf::from(path))
}

fn fetch_small_bytes(agent: &ureq::Agent, url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    if let Some(path) = file_url_to_path(url) {
        let meta = fs::metadata(&path)
            .map_err(|err| UpdateError::Io(format!("stat '{}': {err}", path.display())))?;
        if meta.len() > max_bytes as u64 {
            return Err(UpdateError::InvalidManifest(format!(
                "'{}' exceeds {} bytes",
                path.display(),
                max_bytes
            )));
        }
        return fs::read(&path)
            .map_err(|err| UpdateError::Io(format!("read '{}': {err}", path.display())));
    }

    let mut response = get_following_allowed_redirects(agent, url)?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(UpdateError::Network(format!("HTTP {status} for '{url}'")));
    }

    let mut out = Vec::new();
    let mut limited = response.body_mut().as_reader().take((max_bytes + 1) as u64);
    limited
        .read_to_end(&mut out)
        .map_err(|err| UpdateError::Network(format!("read body for '{url}': {err}")))?;
    if out.len() > max_bytes {
        return Err(UpdateError::InvalidManifest(format!(
            "response from '{url}' exceeds {max_bytes} bytes"
        )));
    }
    Ok(out)
}

pub(crate) fn get_following_allowed_redirects(
    agent: &ureq::Agent,
    initial_url: &str,
) -> Result<ureq::http::Response<ureq::Body>> {
    let mut current_url = initial_url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let response = agent.get(&current_url).call().map_err(|err| {
            UpdateError::Network(format!("HTTP request failed for '{current_url}': {err}"))
        })?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| {
                    UpdateError::Network(format!(
                        "redirect HTTP {status} missing Location header for '{current_url}'"
                    ))
                })?;
            let next_url = resolve_redirect_url(&current_url, location)?;
            if !is_allowed_redirect(initial_url, &next_url) {
                return Err(UpdateError::RedirectDisallowed {
                    from: current_url,
                    to: next_url,
                });
            }
            current_url = next_url;
            continue;
        }
        return Ok(response);
    }
    Err(UpdateError::Network(format!(
        "too many redirects for '{initial_url}'"
    )))
}

fn validate_local_feed_override(feed: &str) -> Result<()> {
    if feed.starts_with("file://")
        || feed.starts_with("http://127.0.0.1:")
        || feed.starts_with("http://[::1]:")
    {
        Ok(())
    } else {
        Err(UpdateError::DisallowedAssetUrl(format!(
            "ONSET_UPDATE_FEED_URL must use http://127.0.0.1:<port>, http://[::1]:<port>, or file://, got '{feed}'"
        )))
    }
}

fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String> {
    let trimmed = location.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Ok(trimmed.to_owned());
    }
    let Some(origin) = extract_origin(base_url) else {
        return Err(UpdateError::RedirectDisallowed {
            from: base_url.to_owned(),
            to: trimmed.to_owned(),
        });
    };
    if trimmed.starts_with('/') {
        Ok(format!("{origin}{trimmed}"))
    } else {
        Ok(format!("{origin}/{trimmed}"))
    }
}

pub(crate) fn is_allowed_redirect(initial_url: &str, target_url: &str) -> bool {
    if initial_url.starts_with("https://github.com/steven-3/onset/releases/") {
        return target_url.starts_with("https://github.com/steven-3/onset/releases/")
            || target_url.starts_with("https://objects.githubusercontent.com/")
            || target_url.starts_with("https://release-assets.githubusercontent.com/");
    }

    // For local test servers, redirects must stay on the exact same origin (host + port).
    match (extract_origin(initial_url), extract_origin(target_url)) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn extract_origin(url: &str) -> Option<&str> {
    let scheme_end = url.find("://")?;
    let after_scheme = &url[scheme_end + 3..];
    let host_end = after_scheme.find('/').unwrap_or(after_scheme.len());
    if host_end == 0 {
        return None;
    }
    Some(&url[..scheme_end + 3 + host_end])
}
