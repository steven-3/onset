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

pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
pub const ANTHROPIC_VERSION: &str = "2026-10-21";

#[derive(Clone)]
pub struct AnthropicProvider {
    id: ProviderId,
    base_url: ValidatedBaseUrl,
    model: String,
    api_key: String,
    agent: Agent,
}

impl fmt::Debug for AnthropicProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnthropicProvider")
            .field("id", &self.id)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl AnthropicProvider {
    pub fn new(
        id: ProviderId,
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self> {
        Self::with_base_url(id, DEFAULT_ANTHROPIC_BASE_URL, model, api_key)
    }

    pub fn with_base_url(
        id: ProviderId,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Result<Self> {
        let base_url = ValidatedBaseUrl::parse(&base_url.into())?;
        let model = model.into().trim().to_owned();
        if model.is_empty() {
            return Err(InflectError::Llm("model name must not be empty".to_owned()));
        }
        let api_key = api_key.into().trim().to_owned();
        if api_key.is_empty() {
            return Err(InflectError::Llm(
                "Anthropic API key must not be empty".to_owned(),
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

    /// Claude Haiku 5.5 thinks before it answers unless asked not to. That takes the time and the
    /// token limit of a dictation, and none of it reaches the text.
    fn thinking(&self) -> Option<Thinking> {
        (self.base_url.host() == "api.anthropic.com" && self.model == "claude-haiku-5-5")
            .then_some(Thinking { kind: "disabled" })
    }

    fn build_payload<'a>(
        &'a self,
        system: Option<&'a str>,
        user: &'a str,
        max_tokens: u32,
        stream: bool,
    ) -> MessagesRequest<'a> {
        MessagesRequest {
            model: &self.model,
            max_tokens,
            stream,
            thinking: self.thinking(),
            system,
            messages: vec![AnthropicMessage {
                role: "user",
                content: user,
            }],
        }
    }

    pub fn test_connection(&self, timeout: Duration) -> ConnectionVerdict {
        let deadline = Instant::now() + timeout;
        let Ok(remaining) = remaining_or_expired(deadline) else {
            return ConnectionVerdict::Unreachable {
                detail: "timeout expired".to_owned(),
            };
        };

        let url = self.base_url.endpoint("v1/messages");
        let payload = self.build_payload(None, "ping", 1, false);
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
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION);

        match req.send(&body) {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                let text = read_bounded_string(resp.body_mut(), ERROR_BODY_LIMIT);
                classify_http_verdict(status, &text, false)
            }
            Err(err) => ConnectionVerdict::Unreachable {
                detail: map_transport_error(err, deadline).to_string(),
            },
        }
    }

    pub fn list_models(&self, timeout: Duration) -> Result<Vec<RemoteModel>> {
        let deadline = Instant::now() + timeout;
        let remaining = remaining_or_expired(deadline)?;
        let url = self.base_url.endpoint("v1/models");

        let mut resp = self
            .agent
            .get(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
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

        let parsed: AnthropicModelsResponse = serde_json::from_str(&body)
            .map_err(|err| InflectError::Llm(format!("invalid Anthropic models JSON: {err}")))?;
        Ok(parsed
            .data
            .into_iter()
            .map(|entry| RemoteModel {
                id: entry.id,
                display_name: entry.display_name,
            })
            .collect())
    }
}

impl LlmProvider for AnthropicProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        let started = Instant::now();
        let remaining = remaining_or_expired(req.deadline)?;
        let url = self.base_url.endpoint("v1/messages");

        let system = (!req.system_prompt.is_empty()).then_some(req.system_prompt.as_str());
        let payload = self.build_payload(system, &req.user_prompt, req.max_tokens.max(1), true);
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
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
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
        let mut saw_message_stop = false;

        let reader = BufReader::new(resp.into_body().into_reader());
        read_sse_events(reader, req.deadline, &mut |event| {
            let data = event.data.trim();
            if data.is_empty() {
                return Ok(ControlFlow::Continue(()));
            }
            let payload: AnthropicStreamEvent = serde_json::from_str(data).map_err(|err| {
                InflectError::Llm(format!("malformed Anthropic SSE event: {err}"))
            })?;

            let event_type = payload
                .kind
                .as_deref()
                .or(event.event.as_deref())
                .unwrap_or("");

            match event_type {
                "message_start" => {
                    if let Some(usage) = payload.message.and_then(|m| m.usage) {
                        prompt_tokens = usage.input_tokens.or(prompt_tokens);
                        completion_tokens = usage.output_tokens.or(completion_tokens);
                    }
                }
                "content_block_delta" => {
                    if let Some(delta) = payload.delta
                        && delta.kind.as_deref() == Some("text_delta")
                        && let Some(text) = delta.text
                        && !text.is_empty()
                    {
                        on_token(&text);
                        full_text.push_str(&text);
                    }
                }
                "message_delta" => {
                    let stopped = payload.delta.and_then(|delta| delta.stop_reason);
                    if stopped.as_deref() == Some("max_tokens") {
                        return Err(cut_off());
                    }
                    if let Some(usage) = payload.usage {
                        completion_tokens = usage.output_tokens.or(completion_tokens);
                    }
                }
                "message_stop" => {
                    saw_message_stop = true;
                    return Ok(ControlFlow::Break(()));
                }
                "error" => {
                    let msg = payload
                        .error
                        .and_then(|e| e.message)
                        .unwrap_or_else(|| "Anthropic stream returned error".to_owned());
                    return Err(InflectError::Llm(msg));
                }
                "ping" | "content_block_start" | "content_block_stop" => {}
                _ => {}
            }

            Ok(ControlFlow::Continue(()))
        })?;

        if !saw_message_stop {
            return Err(InflectError::Llm(
                "Anthropic stream closed before message_stop".to_owned(),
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
struct MessagesRequest<'a> {
    model: &'a str,
    max_tokens: u32,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    thinking: Option<Thinking>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<&'a str>,
    messages: Vec<AnthropicMessage<'a>>,
}

#[derive(Serialize)]
struct Thinking {
    #[serde(rename = "type")]
    kind: &'static str,
}

#[derive(Serialize)]
struct AnthropicMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct AnthropicStreamEvent {
    #[serde(rename = "type")]
    kind: Option<String>,
    message: Option<AnthropicMessageMeta>,
    delta: Option<AnthropicDelta>,
    usage: Option<AnthropicUsage>,
    error: Option<AnthropicStreamError>,
}

#[derive(Deserialize)]
struct AnthropicMessageMeta {
    usage: Option<AnthropicUsage>,
}

#[derive(Deserialize)]
struct AnthropicDelta {
    #[serde(rename = "type")]
    kind: Option<String>,
    text: Option<String>,
    stop_reason: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct AnthropicStreamError {
    message: Option<String>,
}

#[derive(Deserialize)]
struct AnthropicModelsResponse {
    #[serde(default)]
    data: Vec<AnthropicModelEntry>,
}

#[derive(Deserialize)]
struct AnthropicModelEntry {
    id: String,
    display_name: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(base_url: &str, model: &str) -> serde_json::Value {
        let provider =
            AnthropicProvider::with_base_url(ProviderId::new("claude"), base_url, model, "key")
                .expect("provider");
        serde_json::to_value(provider.build_payload(Some("Edit."), "so um hello", 1_024, true))
            .expect("json")
    }

    #[test]
    fn the_default_model_is_asked_not_to_think() {
        assert_eq!(
            request(DEFAULT_ANTHROPIC_BASE_URL, "claude-haiku-5-5"),
            serde_json::json!({
                "model": "claude-haiku-5-5",
                "max_tokens": 1_024,
                "stream": true,
                "thinking": { "type": "disabled" },
                "system": "Edit.",
                "messages": [{ "role": "user", "content": "so um hello" }],
            })
        );
    }

    /// Some models answer a setting they do not know with an error.
    #[test]
    fn no_other_model_or_service_gets_the_setting() {
        for (base_url, model) in [
            (DEFAULT_ANTHROPIC_BASE_URL, "claude-opus-5-6"),
            (DEFAULT_ANTHROPIC_BASE_URL, "claude-haiku-5-5-20260101"),
            ("https://proxy.example.com", "claude-haiku-5-5"),
        ] {
            assert!(
                request(base_url, model).get("thinking").is_none(),
                "{base_url} {model}"
            );
        }
    }
}
