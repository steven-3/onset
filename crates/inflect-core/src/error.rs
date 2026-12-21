use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PermissionKind {
    Microphone,
    Accessibility,
    InputMonitoring,
}

impl fmt::Display for PermissionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Microphone => f.write_str("microphone"),
            Self::Accessibility => f.write_str("accessibility"),
            Self::InputMonitoring => f.write_str("input monitoring"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Error)]
pub enum InflectError {
    #[error("missing {0} permission")]
    Permission(PermissionKind),
    #[error("no speech model configured or installed")]
    NoModel,
    #[error("audio error: {0}")]
    Audio(String),
    #[error("speech-to-text error: {0}")]
    Stt(String),
    #[error("language model error: {0}")]
    Llm(String),
    #[error("delivery error: {0}")]
    Deliver(String),
    #[error("i/o error: {0}")]
    Io(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("not implemented: {0}")]
    NotImplemented(String),
}

impl InflectError {
    pub fn not_implemented(feature: impl Into<String>) -> Self {
        Self::NotImplemented(feature.into())
    }
}

impl From<std::io::Error> for InflectError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, InflectError>;
