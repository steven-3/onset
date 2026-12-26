use crate::http::{
    ConnectionVerdict, ERROR_BODY_LIMIT, JSON_BODY_LIMIT, RemoteModel, ValidatedBaseUrl,
    build_agent, classify_http_verdict, cut_off, elapsed_ms_u32, map_http_status_error,
    map_transport_error, read_bounded_string, read_sse_events, remaining_or_expired,
};
use inflect_core::{InflectError, LlmProvider, LlmRequest, LlmResponse, ProviderId, Result};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::BufReader;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};
use ureq::Agent;

pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";

#[derive(Clone)]
pub struct GeminiProvider {
    id: ProviderId,
    base_url: ValidatedBaseUrl,
    model: String,
    api_key: String,
    agent: Agent,
}

impl fmt::Debug for GeminiProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GeminiProvider")
            .field("id", &self.id)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl GeminiProvider {
    pub fn new(
        id: ProviderId,
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self> {
        Self::with_base_url(id, DEFAULT_GEMINI_BASE_URL, model, api_key)
    }

    pub fn with_base_url(
        id: ProviderId,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self> {
        let base_url = ValidatedBaseUrl::parse(&base_url.into())?;
        let raw_model = model.into();
        let model = raw_model
            .trim()
            .strip_prefix("models/")
            .unwrap_or(raw_model.trim())
            .to_owned();
        if model.is_empty() {
            return Err(InflectError::Llm("model name must not be empty".to_owned()));
        }
        let api_key = api_key.into().trim().to_owned();
        if api_key.is_empty() {
            return Err(InflectError::Llm(
                "Gemini API key must not be empty".to_owned(),
            ));
        }
        let agent = build_agent(base_url.is_loopback());
        Ok(Self {
            id,
            base_url,
            model,
            api_key,
            agent,
        })
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn test_connection(&self, timeout: Duration) -> ConnectionVerdict {
        let deadline = Instant::now() + timeout;
        let Ok(remaining) = remaining_or_expired(deadline) else {
            return ConnectionVerdict::Unreachable {
                detail: "timeout expired".to_owned(),
            };
        };

        let url = self
            .base_url
            .endpoint(&format!("v1beta/models/{}:generateContent", self.model));
        let payload = GenerateContentRequest {
            system_instruction: None,
            contents: vec![GeminiContent {
                role: Some("user"),
                parts: vec![GeminiPartRef { text: "ping" }],
            }],
            generation_config: GenerationConfig {
                max_output_tokens: Some(1),
                temperature: Some(0.0),
            },
        };
        let body = match serde_json::to_string(&payload) {
            Ok(s) => s,
            Err(err) => {
                return ConnectionVerdict::Unreachable {
                    detail: format!("failed to serialize probe: {err}"),
                };
            }
        };

        let req = self
            .agent
            .post(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("content-type", "application/json")
            .header("x-goog-api-key", &self.api_key);

        match req.send(&body) {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                let text = read_bounded_string(resp.body_mut(), ERROR_BODY_LIMIT);
                classify_http_verdict(status, &text, true)
            }
            Err(err) => ConnectionVerdict::Unreachable {
                detail: map_transport_error(err, deadline).to_string(),
            },
        }
    }

    pub fn list_models(&self, timeout: Duration) -> Result<Vec<RemoteModel>> {
        let deadline = Instant::now() + timeout;
        let remaining = remaining_or_expired(deadline)?;
        let url = self.base_url.endpoint("v1beta/models");

        let mut resp = self
            .agent
            .get(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("x-goog-api-key", &self.api_key)
            .call()
            .map_err(|err| map_transport_error(err, deadline))?;

        let status = resp.status().as_u16();
        let retry_after = resp
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(ToOwned::to_owned);
        let body = read_bounded_string(resp.body_mut(), JSON_BODY_LIMIT);
        if !(200..300).contains(&status) {
            return Err(map_http_status_error(
                self.id.as_str(),
                status,
                &body,
                retry_after.as_deref(),
            ));
        }

        let parsed: GeminiModelsResponse = serde_json::from_str(&body)
            .map_err(|err| InflectError::Llm(format!("invalid Gemini models JSON: {err}")))?;
        Ok(parsed
            .models
            .into_iter()
            .filter(|entry| {
                entry.supported_generation_methods.is_empty()
                    || entry
                        .supported_generation_methods
                        .iter()
                        .any(|m| m == "generateContent")
            })
            .map(|entry| {
                let id = entry
                    .name
                    .strip_prefix("models/")
                    .unwrap_or(&entry.name)
                    .to_owned();
                RemoteModel {
                    id,
                    display_name: entry.display_name,
                }
            })
            .collect())
    }
}

impl LlmProvider for GeminiProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        let started = Instant::now();
        let remaining = remaining_or_expired(req.deadline)?;
        let url = self.base_url.endpoint(&format!(
            "v1beta/models/{}:streamGenerateContent?alt=sse",
            self.model
        ));

        let system_instruction = (!req.system_prompt.is_empty()).then(|| GeminiContent {
            role: None,
            parts: vec![GeminiPartRef {
                text: &req.system_prompt,
            }],
        });

        let payload = GenerateContentRequest {
            system_instruction,
            contents: vec![GeminiContent {
                role: Some("user"),
                parts: vec![GeminiPartRef {
                    text: &req.user_prompt,
                }],
            }],
            generation_config: GenerationConfig {
                max_output_tokens: (req.max_tokens > 0).then_some(req.max_tokens),
                temperature: Some(req.temperature),
            },
        };
        let body = serde_json::to_string(&payload)
            .map_err(|err| InflectError::Llm(format!("failed to serialize request: {err}")))?;

        let mut resp = self
            .agent
            .post(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .header("x-goog-api-key", &self.api_key)
            .send(&body)
            .map_err(|err| map_transport_error(err, req.deadline))?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .map(ToOwned::to_owned);
            let err_body = read_bounded_string(resp.body_mut(), ERROR_BODY_LIMIT);
            return Err(map_http_status_error(
                self.id.as_str(),
                status,
                &err_body,
                retry_after.as_deref(),
            ));
        }

        let mut full_text = String::new();
        let mut prompt_tokens = None;
        let mut completion_tokens = None;
        let mut saw_valid_chunk = false;

        let reader = BufReader::new(resp.into_body().into_reader());
        read_sse_events(reader, req.deadline, &mut |event| {
            let data = event.data.trim();
            if data.is_empty() {
                return Ok(ControlFlow::Continue(()));
            }
            let chunk: GenerateContentChunk = serde_json::from_str(data)
                .map_err(|err| InflectError::Llm(format!("malformed Gemini SSE chunk: {err}")))?;

            if let Some(api_err) = chunk.error {
                let msg = api_err
                    .message
                    .unwrap_or_else(|| "Gemini stream returned error".to_owned());
                return Err(InflectError::Llm(msg));
            }

            saw_valid_chunk = true;
            if let Some(usage) = chunk.usage_metadata {
                prompt_tokens = usage.prompt_token_count.or(prompt_tokens);
                completion_tokens = usage.candidates_token_count.or(completion_tokens);
            }

            for candidate in chunk.candidates {
                if let Some(content) = candidate.content {
                    for part in content.parts {
                        if part.thought.unwrap_or(false) {
                            continue;
                        }
                        if let Some(text) = part.text
                            && !text.is_empty()
                        {
                            on_token(&text);
                            full_text.push_str(&text);
                        }
                    }
                }
                if candidate.finish_reason.as_deref() == Some("MAX_TOKENS") {
                    return Err(cut_off());
                }
            }

            Ok(ControlFlow::Continue(()))
        })?;

        if !saw_valid_chunk {
            return Err(InflectError::Llm(
                "Gemini stream ended without any response chunks".to_owned(),
            ));
        }

        Ok(LlmResponse {
            text: full_text,
            infer_ms: elapsed_ms_u32(started),
            prompt_tokens,
            completion_tokens,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerateContentRequest<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<GeminiContent<'a>>,
    contents: Vec<GeminiContent<'a>>,
    generation_config: GenerationConfig,
}

#[derive(Serialize)]
struct GeminiContent<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<&'a str>,
    parts: Vec<GeminiPartRef<'a>>,
}

#[derive(Serialize)]
struct GeminiPartRef<'a> {
    text: &'a str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_output_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateContentChunk {
    #[serde(default)]
    candidates: Vec<GeminiCandidate>,
    usage_metadata: Option<GeminiUsage>,
    error: Option<GeminiError>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiCandidate {
    content: Option<GeminiResponseContent>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct GeminiResponseContent {
    #[serde(default)]
    parts: Vec<GeminiResponsePart>,
}

#[derive(Deserialize)]
struct GeminiResponsePart {
    text: Option<String>,
    thought: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiUsage {
    prompt_token_count: Option<u32>,
    candidates_token_count: Option<u32>,
}

#[derive(Deserialize)]
struct GeminiError {
    message: Option<String>,
}

#[derive(Deserialize)]
struct GeminiModelsResponse {
    #[serde(default)]
    models: Vec<GeminiModelEntry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GeminiModelEntry {
    name: String,
    display_name: Option<String>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}
