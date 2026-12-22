use crate::manifest::{
    Asset, VerifiedManifest, decode_verifying_key, extract_asset_filename, safe_notes_url,
    validate_sha256_hex, verify_manifest_bytes,
};
use crate::{
    ALLOWED_ASSET_URL_PREFIX, NIGHTLY_FEED_URL, RELEASE_PUBLIC_KEY_B64, Result, STABLE_FEED_URL,
    UPDATE_FEED_OVERRIDE_ENV, UpdateError,
};
use ed25519_dalek::VerifyingKey;
use inflect_core::copy::net_refused;
use inflect_core::{BuildInfo, UpdateChannel};
use std::env;
use std::fs;
use std::io::Read as _;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::time::Duration;
use url::{Host, Url};

const MAX_MANIFEST_BYTES: usize = 256 * 1024;
const MAX_SIG_BYTES: usize = 1024;
pub(crate) const MAX_REDIRECTS: usize = 5;

#[derive(Debug, Clone, Copy)]
pub(crate) struct RequestTimeouts {
    pub connect: Duration,
    pub recv_response: Duration,
    pub manifest_recv_body: Duration,
    pub asset_per_read: Duration,
}

impl Default for RequestTimeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(15),
            recv_response: Duration::from_secs(30),
            manifest_recv_body: Duration::from_secs(30),
            asset_per_read: Duration::from_secs(30),
        }
    }
}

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
    timeouts: RequestTimeouts,
}

impl UpdatePolicy {
    /// Production policy using the compiled-in key and strict GitHub asset prefix.
    /// Reads `ONSET_UPDATE_FEED_URL` if set, accepting only parsed `file://` or loopback HTTP
    /// (`127.0.0.1`, `[::1]`, `localhost`) with no userinfo, while keeping
    /// `ALLOWED_ASSET_URL_PREFIX` strictly enforced.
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
            timeouts: RequestTimeouts::default(),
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
            timeouts: RequestTimeouts::default(),
        }
    }

    #[cfg(any(test, feature = "test-keys"))]
    pub fn with_asset_per_read_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.asset_per_read = timeout;
        self
    }

    pub fn verifying_key(&self) -> &VerifyingKey {
        &self.verifying_key
    }

    pub fn allowed_asset_prefix(&self) -> &str {
        &self.allowed_asset_prefix
    }

    pub(crate) fn timeouts(&self) -> RequestTimeouts {
        self.timeouts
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
        let parsed = parse_strict_url(trimmed)
            .ok_or_else(|| UpdateError::DisallowedAssetUrl(trimmed.to_owned()))?;
        if parsed.query().is_some() || parsed.fragment().is_some() {
            return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
        }

        if self.uses_test_key {
            let prefix = parse_strict_url(self.allowed_asset_prefix.trim())
                .ok_or_else(|| UpdateError::DisallowedAssetUrl(trimmed.to_owned()))?;
            if parsed.scheme() != prefix.scheme()
                || parsed.host() != prefix.host()
                || parsed.port_or_known_default() != prefix.port_or_known_default()
            {
                return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
            }
            let prefix_segs = non_empty_segments(&prefix);
            let url_segs = non_empty_segments(&parsed);
            if url_segs.len() <= prefix_segs.len() || url_segs[..prefix_segs.len()] != prefix_segs {
                return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
            }
        } else {
            if parsed.scheme() != "https"
                || has_explicit_port(trimmed)
                || parsed.port().is_some()
                || parsed.host_str() != Some("github.com")
            {
                return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
            }
            let segs: Vec<&str> = parsed
                .path_segments()
                .map(|s| s.collect())
                .unwrap_or_default();
            // Expected shape: /steven-3/onset/releases/download/<tag>/<filename>
            if segs.len() < 6
                || segs.iter().any(|s| s.is_empty())
                || segs[..4] != ["steven-3", "onset", "releases", "download"]
            {
                return Err(UpdateError::DisallowedAssetUrl(trimmed.to_owned()));
            }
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
    let agent = build_manifest_agent(current.version, policy.timeouts());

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

/// Trusts what the system trusts, so a security program that inspects HTTPS does not stop every
/// update. The manifest's signature and the file's SHA-256 are checked all the same.
fn system_tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

/// Small manifest and signature fetches use a bounded total body timeout.
pub(crate) fn build_manifest_agent(version: &str, timeouts: RequestTimeouts) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .tls_config(system_tls())
        .timeout_connect(Some(timeouts.connect))
        .timeout_recv_response(Some(timeouts.recv_response))
        .timeout_recv_body(Some(timeouts.manifest_recv_body))
        .timeout_per_read(Some(timeouts.asset_per_read))
        .user_agent(format!("Onset/{version}"))
        .build()
        .into()
}

/// Large asset downloads use a per-read stall timeout with no total body cap so slow links complete.
pub(crate) fn build_asset_agent(version: &str, timeouts: RequestTimeouts) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .max_redirects(0)
        .tls_config(system_tls())
        .timeout_connect(Some(timeouts.connect))
        .timeout_recv_response(Some(timeouts.recv_response))
        .timeout_recv_body(None)
        .timeout_per_read(Some(timeouts.asset_per_read))
        .user_agent(format!("Onset/{version}"))
        .build()
        .into()
}

pub(crate) fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let parsed = Url::parse(url).ok()?;
    if parsed.scheme() != "file" {
        return None;
    }
    parsed.to_file_path().ok()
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
        return Err(UpdateError::Network(net_refused(status)));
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
            UpdateError::Network(inflect_core::web_request_failure(&current_url, &err))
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
    let trimmed = feed.trim();
    let parsed = parse_strict_url(trimmed).ok_or_else(|| {
        UpdateError::DisallowedAssetUrl(format!(
            "ONSET_UPDATE_FEED_URL is not a valid local feed URL: '{feed}'"
        ))
    })?;
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(UpdateError::DisallowedAssetUrl(format!(
            "ONSET_UPDATE_FEED_URL must not contain a query or fragment: '{feed}'"
        )));
    }
    match parsed.scheme() {
        "file" => {
            if let Some(host) = parsed.host_str()
                && !host.eq_ignore_ascii_case("localhost")
            {
                return Err(UpdateError::DisallowedAssetUrl(format!(
                    "ONSET_UPDATE_FEED_URL file URL must be local: '{feed}'"
                )));
            }
            parsed.to_file_path().map_err(|()| {
                UpdateError::DisallowedAssetUrl(format!(
                    "ONSET_UPDATE_FEED_URL file URL is not a valid local path: '{feed}'"
                ))
            })?;
            Ok(())
        }
        "http" => {
            let is_loopback = match parsed.host() {
                Some(Host::Ipv4(ip)) => ip == Ipv4Addr::LOCALHOST,
                Some(Host::Ipv6(ip)) => ip == Ipv6Addr::LOCALHOST,
                Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
                None => false,
            };
            if is_loopback {
                Ok(())
            } else {
                Err(UpdateError::DisallowedAssetUrl(format!(
                    "ONSET_UPDATE_FEED_URL http host must be 127.0.0.1, [::1], or localhost: '{feed}'"
                )))
            }
        }
        _ => Err(UpdateError::DisallowedAssetUrl(format!(
            "ONSET_UPDATE_FEED_URL must use file:// or http:// loopback: '{feed}'"
        ))),
    }
}

fn resolve_redirect_url(base_url: &str, location: &str) -> Result<String> {
    let trimmed = location.trim();
    if trimmed.is_empty() || raw_path_has_forbidden_segments(trimmed) {
        return Err(UpdateError::RedirectDisallowed {
            from: base_url.to_owned(),
            to: trimmed.to_owned(),
        });
    }
    let base = Url::parse(base_url).map_err(|_| UpdateError::RedirectDisallowed {
        from: base_url.to_owned(),
        to: trimmed.to_owned(),
    })?;
    let joined = base
        .join(trimmed)
        .map_err(|_| UpdateError::RedirectDisallowed {
            from: base_url.to_owned(),
            to: trimmed.to_owned(),
        })?;
    // Preserve raw authority on absolute or scheme-relative redirects so `is_allowed_redirect`
    // sees any explicit port (including `:443`) or userinfo before WHATWG normalization drops it.
    if trimmed.contains("://") {
        Ok(trimmed.to_owned())
    } else if trimmed.starts_with("//") {
        Ok(format!("{}:{trimmed}", base.scheme()))
    } else {
        Ok(joined.into())
    }
}

pub(crate) fn is_allowed_redirect(initial_url: &str, target_url: &str) -> bool {
    let Some(initial) = parse_strict_url(initial_url) else {
        return false;
    };
    let Some(target) = parse_strict_url(target_url) else {
        return false;
    };

    if is_github_releases_url(initial_url, &initial) {
        if target.scheme() != "https" || has_explicit_port(target_url) || target.port().is_some() {
            return false;
        }
        return match target.host_str() {
            Some("github.com") => {
                let segs = non_empty_segments(&target);
                segs.len() >= 4 && segs[..3] == ["steven-3", "onset", "releases"]
            }
            Some("objects.githubusercontent.com")
            | Some("release-assets.githubusercontent.com") => true,
            _ => false,
        };
    }

    // For local test servers, redirects must stay on the exact same scheme, host, and port.
    target.scheme() == initial.scheme()
        && target.host() == initial.host()
        && target.port_or_known_default() == initial.port_or_known_default()
}

pub(crate) fn is_safe_repo_url(raw: &str) -> bool {
    let Some(parsed) = parse_strict_url(raw) else {
        return false;
    };
    if parsed.scheme() != "https"
        || has_explicit_port(raw)
        || parsed.port().is_some()
        || parsed.host_str() != Some("github.com")
    {
        return false;
    }
    let segs = non_empty_segments(&parsed);
    segs.len() >= 2 && segs[..2] == ["steven-3", "onset"]
}

fn is_github_releases_url(raw: &str, parsed: &Url) -> bool {
    if parsed.scheme() != "https"
        || has_explicit_port(raw)
        || parsed.port().is_some()
        || parsed.host_str() != Some("github.com")
    {
        return false;
    }
    let segs = non_empty_segments(parsed);
    segs.len() >= 4 && segs[..3] == ["steven-3", "onset", "releases"]
}

/// Parses a URL while rejecting userinfo, backslashes, control characters, and raw or
/// percent-encoded path traversal segments (`.`, `..`, `%2e%2e`, `%2f`, `%5c`) before the
/// WHATWG URL parser normalizes them away.
fn parse_strict_url(raw: &str) -> Option<Url> {
    if raw.is_empty() || raw.contains('\\') || raw.bytes().any(|b| b.is_ascii_control()) {
        return None;
    }
    if raw_path_has_forbidden_segments(raw) || raw_authority_has_userinfo(raw) {
        return None;
    }
    let parsed = Url::parse(raw).ok()?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    if let Some(segments) = parsed.path_segments() {
        for seg in segments {
            if is_forbidden_segment(seg) {
                return None;
            }
        }
    }
    Some(parsed)
}

fn raw_path_has_forbidden_segments(raw: &str) -> bool {
    if raw.contains('\\') {
        return true;
    }
    let without_query = raw.split(['?', '#']).next().unwrap_or(raw);
    let path_part = if let Some(scheme_end) = without_query.find("://") {
        let after_scheme = &without_query[scheme_end + 3..];
        match after_scheme.find('/') {
            Some(slash) => &after_scheme[slash..],
            None => "",
        }
    } else {
        without_query
    };
    path_part.split('/').any(is_forbidden_segment)
}

fn is_forbidden_segment(segment: &str) -> bool {
    if segment == "." || segment == ".." {
        return true;
    }
    let Some(once) = percent_decode_once(segment) else {
        return true;
    };
    let Some(twice) = percent_decode_once(&once) else {
        return true;
    };
    for candidate in [&once, &twice] {
        if candidate == "."
            || candidate == ".."
            || candidate.contains('/')
            || candidate.contains('\\')
            || candidate.bytes().any(|b| b.is_ascii_control())
        {
            return true;
        }
    }
    false
}

fn percent_decode_once(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_val(bytes[i + 1])?;
            let lo = hex_val(bytes[i + 2])?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn raw_authority_has_userinfo(raw: &str) -> bool {
    let Some(scheme_end) = raw.find("://") else {
        return false;
    };
    let after_scheme = &raw[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    after_scheme[..authority_end].contains('@')
}

/// Returns true if the raw URL authority specifies an explicit port (including `:443`).
fn has_explicit_port(raw: &str) -> bool {
    let Some(scheme_end) = raw.find("://") else {
        return false;
    };
    let after_scheme = &raw[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if let Some(rest) = host_port.strip_prefix('[') {
        let Some(end_bracket) = rest.find(']') else {
            return true;
        };
        rest[end_bracket + 1..].contains(':')
    } else {
        host_port.contains(':')
    }
}

fn non_empty_segments(url: &Url) -> Vec<&str> {
    url.path_segments()
        .map(|s| s.filter(|seg| !seg.is_empty()).collect())
        .unwrap_or_default()
}
