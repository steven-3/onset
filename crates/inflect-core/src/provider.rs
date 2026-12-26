use crate::ids::{ModelId, ProviderId, SecretRef};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderKind {
    LocalLlama {
        model: ModelId,
    },
    OpenAiCompatible {
        base_url: String,
        model: String,
        key: Option<SecretRef>,
    },
    Anthropic {
        model: String,
        key: SecretRef,
    },
    Gemini {
        model: String,
        key: SecretRef,
    },
}

impl ProviderKind {
    /// Where its API key is kept.
    pub fn key(&self) -> Option<&SecretRef> {
        match self {
            Self::LocalLlama { .. } => None,
            Self::OpenAiCompatible { key, .. } => key.as_ref(),
            Self::Anthropic { key, .. } | Self::Gemini { key, .. } => Some(key),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: ProviderId,
    pub name: String,
    pub kind: ProviderKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderProtocol {
    OpenAiCompatible,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub requires_api_key: bool,
}

pub const PROVIDER_PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "openai",
        name: "OpenAI",
        base_url: "https://api.openai.com/v1",
        default_model: "gpt-4.1-mini",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "anthropic",
        name: "Anthropic",
        base_url: "https://api.anthropic.com",
        default_model: "claude-haiku-5-5",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "gemini",
        name: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com",
        default_model: "gemini-3.5-flash-lite",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "groq",
        name: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        default_model: "llama-3.3-70b-versatile",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "openrouter",
        name: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        default_model: "openai/gpt-4.1-mini",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "cerebras",
        name: "Cerebras",
        base_url: "https://api.cerebras.ai/v1",
        default_model: "qwen-3.8-27b",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "together",
        name: "Together",
        base_url: "https://api.together.ai/v1",
        default_model: "Qwen/Qwen3.5-9B",
        requires_api_key: true,
    },
    ProviderPreset {
        id: "ollama",
        name: "Ollama",
        base_url: "http://127.0.0.1:11434/v1",
        default_model: "llama3.2",
        requires_api_key: false,
    },
    ProviderPreset {
        id: "lmstudio",
        name: "LM Studio",
        base_url: "http://127.0.0.1:1234/v1",
        default_model: "local-model",
        requires_api_key: false,
    },
];

impl ProviderPreset {
    pub fn protocol(&self) -> ProviderProtocol {
        match self.id {
            "anthropic" => ProviderProtocol::Anthropic,
            "gemini" => ProviderProtocol::Gemini,
            _ => ProviderProtocol::OpenAiCompatible,
        }
    }

    pub fn to_config(&self, model: Option<String>, key: Option<SecretRef>) -> ProviderConfig {
        let model = model.unwrap_or_else(|| self.default_model.to_owned());
        let kind = match self.protocol() {
            ProviderProtocol::Anthropic => ProviderKind::Anthropic {
                model,
                key: key.unwrap_or_else(|| SecretRef::new(format!("provider.{}", self.id))),
            },
            ProviderProtocol::Gemini => ProviderKind::Gemini {
                model,
                key: key.unwrap_or_else(|| SecretRef::new(format!("provider.{}", self.id))),
            },
            ProviderProtocol::OpenAiCompatible => ProviderKind::OpenAiCompatible {
                base_url: self.base_url.to_owned(),
                model,
                key,
            },
        };
        ProviderConfig {
            id: ProviderId::new(self.id),
            name: self.name.to_owned(),
            kind,
        }
    }
}

pub fn find_provider_preset(id: &str) -> Option<&'static ProviderPreset> {
    PROVIDER_PRESETS.iter().find(|preset| preset.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_cover_all_named_providers_with_expected_protocols() {
        for id in [
            "openai",
            "anthropic",
            "gemini",
            "groq",
            "openrouter",
            "cerebras",
            "together",
            "ollama",
            "lmstudio",
        ] {
            let preset = find_provider_preset(id).unwrap_or_else(|| panic!("missing preset {id}"));
            let cfg = preset.to_config(None, Some(SecretRef::new("test-key")));
            match id {
                "anthropic" => assert!(matches!(cfg.kind, ProviderKind::Anthropic { .. })),
                "gemini" => assert!(matches!(cfg.kind, ProviderKind::Gemini { .. })),
                _ => assert!(matches!(cfg.kind, ProviderKind::OpenAiCompatible { .. })),
            }
        }
    }
}
