use serde::{Deserialize, Serialize};
use std::fmt;

/// Release channel the updater follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    Stable,
    Nightly,
}

impl UpdateChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "stable" => Some(Self::Stable),
            "nightly" => Some(Self::Nightly),
            _ => None,
        }
    }
}

impl fmt::Display for UpdateChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Channel this binary was compiled for. Local builds without `ONSET_*` env vars are `Dev`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildChannel {
    Stable,
    Nightly,
    Dev,
}

impl BuildChannel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Nightly => "nightly",
            Self::Dev => "dev",
        }
    }

    pub const fn from_compiled(raw: &str) -> Self {
        match raw.as_bytes() {
            b"stable" => Self::Stable,
            b"nightly" => Self::Nightly,
            _ => Self::Dev,
        }
    }
}

impl fmt::Display for BuildChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Compiled-in metadata describing the running build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuildInfo {
    pub version: &'static str,
    pub build: u64,
    pub channel: BuildChannel,
}

impl BuildInfo {
    pub fn current() -> Self {
        let build = env!("INFLECT_COMPILED_BUILD").parse::<u64>().unwrap_or(0);
        Self {
            version: env!("INFLECT_COMPILED_VERSION"),
            build,
            channel: BuildChannel::from_compiled(env!("INFLECT_COMPILED_CHANNEL")),
        }
    }

    /// Version, channel and build in one line, as History and the log keep it per dictation.
    pub fn stamp(&self) -> String {
        format!("{} {} {}", self.version, self.channel, self.build)
    }

    /// Development builds have build 0 or channel `dev` and never auto-check for updates.
    pub const fn is_dev(&self) -> bool {
        matches!(self.channel, BuildChannel::Dev) || self.build == 0
    }

    /// The default update channel follows the channel the installed build came from.
    pub const fn default_update_channel(&self) -> UpdateChannel {
        match self.channel {
            BuildChannel::Nightly => UpdateChannel::Nightly,
            BuildChannel::Stable | BuildChannel::Dev => UpdateChannel::Stable,
        }
    }
}

/// Encodes a `YYYYMMDDHHMM` build number into a three-part macOS `CFBundleVersion` (`A.B.C`)
/// without leading zeros so numeric version comparisons preserve the exact order of `build`.
pub fn format_cf_bundle_version(build: u64) -> String {
    let major = build / 100_000_000;
    let minor = (build / 10_000) % 10_000;
    let patch = build % 10_000;
    format!("{major}.{minor}.{patch}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_build_without_env_vars_is_dev() {
        let info = BuildInfo::current();
        assert_eq!(info.channel, BuildChannel::Dev);
        assert_eq!(info.build, 0);
        assert!(info.is_dev());
        assert_eq!(info.default_update_channel(), UpdateChannel::Stable);
    }

    #[test]
    fn nightly_build_defaults_update_channel_to_nightly() {
        let nightly = BuildInfo {
            version: "0.2.0-nightly.20261221",
            build: 202612212230,
            channel: BuildChannel::Nightly,
        };
        assert!(!nightly.is_dev());
        assert_eq!(nightly.default_update_channel(), UpdateChannel::Nightly);
    }
}
