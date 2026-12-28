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
    /// The user's own ChatGPT plan. `key` names the record of the sign-in, not an API key.
    ChatGpt {
        model: String,
        key: SecretRef,
    },
}

impl ProviderKind {
    /// Where its API key, or its sign-in, is kept.
    pub fn key(&self) -> Option<&SecretRef> {
        match self {
            Self::LocalLlama { .. } => None,
            Self::OpenAiCompatible { key, .. } => key.as_ref(),
            Self::Anthropic { key, .. } | Self::Gemini { key, .. } | Self::ChatGpt { key, .. } => {
                Some(key)
            }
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
    /// Signed in to in the browser instead of with a key.
    ChatGpt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub base_url: &'static str,
    pub default_model: &'static str,
    pub requires_api_key: bool,
}

/// The preset, the provider and the secret of the ChatGPT plan. There is one of each.
pub const CHATGPT_ID: &str = "chatgpt";

pub const PROVIDER_PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: CHATGPT_ID,
        name: "ChatGPT",
        base_url: "https://api.openai.com/v1",
        default_model: "gpt-6-luna",
        requires_api_key: false,
    },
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
    // Reached as other services are. xAI calls this way in an older one and goes on serving it.
    ProviderPreset {
        id: "grok",
        name: "Grok",
        base_url: "https://api.grok.com/v1",
        default_model: "grok-4.3",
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
        default_model: "deepseek/deepseek-v4.1-flash-1214",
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
            CHATGPT_ID => ProviderProtocol::ChatGpt,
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
            ProviderProtocol::ChatGpt => ProviderKind::ChatGpt {
                model,
                key: chatgpt_secret(),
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

/// Where the sign-in to ChatGPT is kept.
pub fn chatgpt_secret() -> SecretRef {
    SecretRef::new(format!("provider.{CHATGPT_ID}"))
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
            "chatgpt",
            "openai",
            "anthropic",
            "gemini",
            "grok",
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
                "chatgpt" => assert!(matches!(
                    cfg.kind,
                    ProviderKind::ChatGpt { model, .. } if model == "gpt-6-luna"
                )),
                "gemini" => assert!(matches!(cfg.kind, ProviderKind::Gemini { .. })),
                _ => assert!(matches!(cfg.kind, ProviderKind::OpenAiCompatible { .. })),
            }
        }
    }

    #[test]
    fn a_service_saved_before_chatgpt_still_loads() {
        let saved = r#"{"id":"gemini","name":"Google Gemini",
            "kind":{"Gemini":{"model":"gemini-3.5-flash-lite","key":"provider.gemini"}}}"#;
        let config: ProviderConfig = serde_json::from_str(saved).expect("an older service");
        assert!(matches!(config.kind, ProviderKind::Gemini { .. }));

        let chatgpt = find_provider_preset(CHATGPT_ID)
            .expect("preset")
            .to_config(None, None);
        let json = serde_json::to_string(&chatgpt).expect("json");
        assert_eq!(
            serde_json::from_str::<ProviderConfig>(&json).expect("ChatGPT"),
            chatgpt
        );
    }
}
