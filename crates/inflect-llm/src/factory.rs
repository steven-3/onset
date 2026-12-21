use crate::anthropic::AnthropicProvider;
use crate::gemini::GeminiProvider;
use crate::http::{ConnectionVerdict, RemoteModel};
use crate::local::{LocalLlamaOptions, LocalLlamaProvider};
use crate::openai::OpenAiCompatibleProvider;
use inflect_core::{
    DataPaths, InflectError, LlmProvider, ModelId, ProviderConfig, ProviderKind, Result, SecretRef,
    SecretStore,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Debug, Clone, Default)]
pub struct ProviderBuildOptions {
    pub models_dir: Option<PathBuf>,
    pub local_options: LocalLlamaOptions,
}

pub fn build_provider(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
) -> Result<Box<dyn LlmProvider>> {
    build_provider_with_options(config, secrets, &ProviderBuildOptions::default())
}

pub fn build_provider_with_options(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
    options: &ProviderBuildOptions,
) -> Result<Box<dyn LlmProvider>> {
    match &config.kind {
        ProviderKind::LocalLlama { model } => {
            let model_path = resolve_local_model_path(model, options.models_dir.as_deref())?;
            let provider = LocalLlamaProvider::with_options(
                config.id.clone(),
                model_path,
                options.local_options.clone(),
            );
            Ok(Box::new(provider))
        }
        ProviderKind::OpenAiCompatible {
            base_url,
            model,
            key,
        } => {
            let api_key = match key {
                Some(secret_ref) => Some(load_required_secret(secrets, secret_ref)?),
                None => None,
            };
            let provider =
                OpenAiCompatibleProvider::new(config.id.clone(), base_url, model, api_key)?;
            Ok(Box::new(provider))
        }
        ProviderKind::Anthropic { model, key } => {
            let api_key = load_required_secret(secrets, key)?;
            let provider = AnthropicProvider::new(config.id.clone(), model, api_key)?;
            Ok(Box::new(provider))
        }
        ProviderKind::Gemini { model, key } => {
            let api_key = load_required_secret(secrets, key)?;
            let provider = GeminiProvider::new(config.id.clone(), model, api_key)?;
            Ok(Box::new(provider))
        }
    }
}

pub fn test_connection(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
    timeout: Duration,
) -> ConnectionVerdict {
    test_connection_with_options(config, secrets, &ProviderBuildOptions::default(), timeout)
}

pub fn test_connection_with_options(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
    options: &ProviderBuildOptions,
    timeout: Duration,
) -> ConnectionVerdict {
    match &config.kind {
        ProviderKind::LocalLlama { model } => {
            let model_path = match resolve_local_model_path(model, options.models_dir.as_deref()) {
                Ok(path) => path,
                Err(err) => {
                    return ConnectionVerdict::WrongModel {
                        detail: err.to_string(),
                    };
                }
            };
            let provider = LocalLlamaProvider::with_options(
                config.id.clone(),
                model_path,
                options.local_options.clone(),
            );
            provider.test_connection(timeout)
        }
        ProviderKind::OpenAiCompatible {
            base_url,
            model,
            key,
        } => {
            let api_key = match key {
                Some(secret_ref) => match load_required_secret(secrets, secret_ref) {
                    Ok(secret) => Some(secret),
                    Err(err) => {
                        return ConnectionVerdict::BadKey {
                            detail: err.to_string(),
                        };
                    }
                },
                None => None,
            };
            match OpenAiCompatibleProvider::new(config.id.clone(), base_url, model, api_key) {
                Ok(provider) => provider.test_connection(timeout),
                Err(err) => ConnectionVerdict::Unreachable {
                    detail: err.to_string(),
                },
            }
        }
        ProviderKind::Anthropic { model, key } => {
            let api_key = match load_required_secret(secrets, key) {
                Ok(secret) => secret,
                Err(err) => {
                    return ConnectionVerdict::BadKey {
                        detail: err.to_string(),
                    };
                }
            };
            match AnthropicProvider::new(config.id.clone(), model, api_key) {
                Ok(provider) => provider.test_connection(timeout),
                Err(err) => ConnectionVerdict::Unreachable {
                    detail: err.to_string(),
                },
            }
        }
        ProviderKind::Gemini { model, key } => {
            let api_key = match load_required_secret(secrets, key) {
                Ok(secret) => secret,
                Err(err) => {
                    return ConnectionVerdict::BadKey {
                        detail: err.to_string(),
                    };
                }
            };
            match GeminiProvider::new(config.id.clone(), model, api_key) {
                Ok(provider) => provider.test_connection(timeout),
                Err(err) => ConnectionVerdict::Unreachable {
                    detail: err.to_string(),
                },
            }
        }
    }
}

pub fn list_models(
    config: &ProviderConfig,
    secrets: &dyn SecretStore,
    timeout: Duration,
) -> Result<Vec<RemoteModel>> {
    match &config.kind {
        ProviderKind::LocalLlama { .. } => Err(InflectError::Llm(
            "local llama provider does not expose a remote model list; inspect the local model store"
                .to_owned(),
        )),
        ProviderKind::OpenAiCompatible {
            base_url,
            model,
            key,
        } => {
            let api_key = match key {
                Some(secret_ref) => Some(load_required_secret(secrets, secret_ref)?),
                None => None,
            };
            let provider =
                OpenAiCompatibleProvider::new(config.id.clone(), base_url, model, api_key)?;
            provider.list_models(timeout)
        }
        ProviderKind::Anthropic { model, key } => {
            let api_key = load_required_secret(secrets, key)?;
            let provider = AnthropicProvider::new(config.id.clone(), model, api_key)?;
            provider.list_models(timeout)
        }
        ProviderKind::Gemini { model, key } => {
            let api_key = load_required_secret(secrets, key)?;
            let provider = GeminiProvider::new(config.id.clone(), model, api_key)?;
            provider.list_models(timeout)
        }
    }
}

fn load_required_secret(secrets: &dyn SecretStore, secret_ref: &SecretRef) -> Result<String> {
    let secret = secrets.get(secret_ref)?.ok_or_else(|| {
        InflectError::Llm(format!(
            "missing API key for secret reference '{}'",
            secret_ref.as_str()
        ))
    })?;
    let trimmed = secret.trim();
    if trimmed.is_empty() {
        return Err(InflectError::Llm(format!(
            "API key for secret reference '{}' is empty",
            secret_ref.as_str()
        )));
    }
    Ok(trimmed.to_owned())
}

fn resolve_local_model_path(model: &ModelId, models_dir: Option<&Path>) -> Result<PathBuf> {
    let raw = model.as_str().trim();
    if raw.is_empty() {
        return Err(InflectError::Llm(
            "local model id must not be empty".to_owned(),
        ));
    }
    let direct = PathBuf::from(raw);
    if direct.is_absolute() || direct.exists() {
        return Ok(direct);
    }

    let dir = match models_dir {
        Some(dir) => dir.to_path_buf(),
        None => DataPaths::resolve()?.models_dir(),
    };

    let exact = dir.join(raw);
    if exact.exists() {
        return Ok(exact);
    }

    if !raw.ends_with(".gguf") {
        let with_ext = dir.join(format!("{raw}.gguf"));
        if with_ext.exists() {
            return Ok(with_ext);
        }
        return Ok(with_ext);
    }

    Ok(exact)
}
