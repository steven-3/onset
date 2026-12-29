use crate::http::{
    ConnectionVerdict, ERROR_BODY_LIMIT, ValidatedBaseUrl, broken_off, build_agent,
    classify_http_verdict, cut_off, elapsed_ms_u32, map_http_status_error, map_transport_error,
    open_connection, read_bounded_string, read_sse_events, remaining_or_expired,
};
use inflect_core::{InflectError, LlmProvider, LlmRequest, LlmResponse, ProviderId, Result};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::io::BufReader;
use std::ops::ControlFlow;
use std::time::{Duration, Instant};
use ureq::Agent;

/// For the tokens a model thinks in, which count too.
const ROOM_TO_THINK: u32 = 4_096;

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    id: ProviderId,
    base_url: ValidatedBaseUrl,
    model: String,
    api_key: Option<String>,
    agent: Agent,
}

impl fmt::Debug for OpenAiCompatibleProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenAiCompatibleProvider")
            .field("id", &self.id)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &self.api_key.as_ref().map(|_| "[REDACTED]"))
            .finish()
    }
}

impl OpenAiCompatibleProvider {
    pub fn new(
        id: ProviderId,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key: Option<String>,
    ) -> Result<Self> {
        let base_url = ValidatedBaseUrl::parse(&base_url.into())?;
        let model = model.into().trim().to_owned();
        if model.is_empty() {
            return Err(InflectError::Llm("model name must not be empty".to_owned()));
        }
        let api_key = api_key.and_then(|k| {
            let trimmed = k.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            }
        });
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

        let url = self.base_url.endpoint("chat/completions");
        let payload = self.build_payload("", "ping", 1, 0.0, false);
        let body = match serde_json::to_string(&payload) {
            Ok(s) => s,
            Err(err) => {
                return ConnectionVerdict::Unreachable {
                    detail: format!("failed to serialize probe: {err}"),
                };
            }
        };

        let mut req = self
            .agent
            .post(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("content-type", "application/json");
        if let Some(key) = &self.api_key {
            req = req.header("authorization", format!("Bearer {key}"));
        }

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

    fn build_payload<'a>(
        &'a self,
        system_prompt: &'a str,
        user_prompt: &'a str,
        max_tokens: u32,
        temperature: f32,
        stream: bool,
    ) -> ChatCompletionsRequest<'a> {
        let mut messages = Vec::with_capacity(2);
        if !system_prompt.is_empty() {
            messages.push(ChatMessage {
                role: "system",
                content: system_prompt,
            });
        }
        messages.push(ChatMessage {
            role: "user",
            content: user_prompt,
        });

        let use_completion_tokens = self.uses_max_completion_tokens();
        let room = if self.always_thinks() {
            ROOM_TO_THINK
        } else {
            0
        };
        let token_limit = (max_tokens > 0).then(|| max_tokens.saturating_add(room));
        let (max_tokens_field, max_completion_tokens_field) = if use_completion_tokens {
            (None, token_limit)
        } else {
            (token_limit, None)
        };

        ChatCompletionsRequest {
            model: &self.model,
            messages,
            stream,
            temperature: if use_completion_tokens {
                None
            } else {
                Some(temperature)
            },
            max_tokens: max_tokens_field,
            max_completion_tokens: max_completion_tokens_field,
            reasoning_effort: self.reasoning_effort(),
            reasoning: self
                .is_openrouters_default()
                .then_some(Reasoning { effort: "none" }),
            provider: self.is_openrouters_default().then_some(Hosts {
                order: &["primeintellect"],
                zdr: true,
            }),
        }
    }

    /// OpenRouter's default model thinks before it answers unless asked not to, and some sixty
    /// companies run it. The first in the order answers a dictation in a quarter of a second.
    /// Another one takes over only while that one is down, and only one that keeps no text.
    fn is_openrouters_default(&self) -> bool {
        self.base_url.host() == "openrouter.ai" && self.model == "deepseek/deepseek-v4.1-flash-1214"
    }

    /// Cerebras, xAI and OpenAI run their default models with reasoning unless asked not to. That
    /// takes the time and the token limit of a dictation, and none of it reaches the text.
    fn reasoning_effort(&self) -> Option<&'static str> {
        if self.always_thinks() {
            return Some("low");
        }
        matches!(
            (self.base_url.host(), self.model.as_str()),
            ("api.cerebras.ai", "qwen-3.8-27b")
                | ("api.grok.com", "grok-4.3")
                | ("api.openai.com", "gpt-6-luna")
        )
        .then_some("none")
    }

    /// Groq's default model cannot do without reasoning. It gets the least of it, and says it beside
    /// the answer and not in it.
    fn always_thinks(&self) -> bool {
        self.base_url.host() == "api.groq.com" && self.model == "openai/gpt-oss-120b"
    }

    fn uses_max_completion_tokens(&self) -> bool {
        if self.base_url.host() != "api.openai.com" {
            return false;
        }
        let m = self.model.as_str();
        ["gpt-5", "gpt-6", "o1", "o3", "o4"]
            .iter()
            .any(|family| m.starts_with(family))
    }
}

impl LlmProvider for OpenAiCompatibleProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn warm(&self, deadline: Instant) -> Result<()> {
        open_connection(&self.agent, &self.base_url, deadline)
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        let started = Instant::now();
        let remaining = remaining_or_expired(req.deadline)?;
        let url = self.base_url.endpoint("chat/completions");

        let payload = self.build_payload(
            &req.system_prompt,
            &req.user_prompt,
            req.max_tokens,
            req.temperature,
            true,
        );
        let body = serde_json::to_string(&payload)
            .map_err(|err| InflectError::Llm(format!("failed to serialize request: {err}")))?;

        let mut http_req = self
            .agent
            .post(&url)
            .config()
            .timeout_global(Some(remaining))
            .build()
            .header("content-type", "application/json")
            .header("accept", "text/event-stream");
        if let Some(key) = &self.api_key {
            http_req = http_req.header("authorization", format!("Bearer {key}"));
        }

        let mut resp = http_req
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
        let mut saw_done = false;
        let mut saw_valid_chunk = false;
        // Every service says why it stopped, before `[DONE]` or in place of it.
        let mut saw_finish = false;

        let reader = BufReader::new(resp.into_body().into_reader());
        read_sse_events(reader, req.deadline, &mut |event| {
            let data = event.data.trim();
            if data.is_empty() {
                return Ok(ControlFlow::Continue(()));
            }
            if data == "[DONE]" {
                saw_done = true;
                return Ok(ControlFlow::Break(()));
            }

            let chunk: ChatCompletionChunk = serde_json::from_str(data).map_err(|err| {
                InflectError::Llm(format!("malformed OpenAI-compatible SSE chunk: {err}"))
            })?;

            if let Some(api_err) = chunk.error {
                let msg = api_err
                    .message
                    .unwrap_or_else(|| "provider stream returned error".to_owned());
                return Err(InflectError::Llm(msg));
            }

            saw_valid_chunk = true;
            if let Some(usage) = chunk.usage {
                prompt_tokens = usage.prompt_tokens.or(prompt_tokens);
                // With thoughts in them they are no measure of the text.
                if !self.always_thinks() {
                    completion_tokens = usage.completion_tokens.or(completion_tokens);
                }
            }

            for choice in chunk.choices {
                if let Some(text) = choice.delta.and_then(|d| d.content)
                    && !text.is_empty()
                {
                    on_token(&text);
                    full_text.push_str(&text);
                }
                if choice.finish_reason.as_deref() == Some("length") {
                    return Err(cut_off());
                }
                saw_finish |= choice.finish_reason.is_some();
            }

            Ok(ControlFlow::Continue(()))
        })?;

        if !saw_valid_chunk && !saw_done {
            return Err(InflectError::Llm(
                "provider stream ended without any completion chunks".to_owned(),
            ));
        }
        if !saw_done && !saw_finish && !full_text.is_empty() {
            return Err(broken_off());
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
struct ChatCompletionsRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    stream: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_completion_tokens: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<Reasoning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<Hosts>,
}

#[derive(Serialize)]
struct Reasoning {
    effort: &'static str,
}

/// Which companies OpenRouter may send a request to.
#[derive(Serialize)]
struct Hosts {
    order: &'static [&'static str],
    /// Only those that keep nothing of it.
    zdr: bool,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatCompletionChunk {
    #[serde(default)]
    choices: Vec<ChunkChoice>,
    usage: Option<ChunkUsage>,
    error: Option<InlineError>,
}

#[derive(Deserialize)]
struct ChunkChoice {
    delta: Option<ChunkDelta>,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct ChunkDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ChunkUsage {
    prompt_tokens: Option<u32>,
    completion_tokens: Option<u32>,
}

#[derive(Deserialize)]
struct InlineError {
    message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(host: &str, model: &str) -> serde_json::Value {
        let provider = OpenAiCompatibleProvider::new(
            ProviderId::new("service"),
            format!("https://{host}/v1"),
            model,
            Some("key".to_owned()),
        )
        .expect("provider");
        serde_json::to_value(provider.build_payload("Edit.", "so um hello", 1_024, 0.0, true))
            .expect("json")
    }

    #[test]
    fn the_default_models_of_cerebras_and_xai_are_asked_not_to_reason() {
        for (host, model) in [
            ("api.cerebras.ai", "qwen-3.8-27b"),
            ("api.grok.com", "grok-4.3"),
        ] {
            let body = request(host, model);
            assert_eq!(body["reasoning_effort"], "none");
            assert_eq!(body["max_tokens"], 1_024);
        }
    }

    #[test]
    fn groqs_default_thinks_as_little_as_it_can_with_room_for_it() {
        let preset = inflect_core::find_provider_preset("groq").expect("preset");
        let body = request("api.groq.com", preset.default_model);
        assert_eq!(body["reasoning_effort"], "low");
        assert_eq!(body["max_tokens"], 1_024 + ROOM_TO_THINK);
    }

    #[test]
    fn openais_default_is_asked_not_to_reason_and_gets_the_new_limit() {
        let preset = inflect_core::find_provider_preset("openai").expect("preset");
        let body = request("api.openai.com", preset.default_model);
        assert_eq!(body["reasoning_effort"], "none");
        assert_eq!(body["max_completion_tokens"], 1_024);
        for old in ["max_tokens", "temperature"] {
            assert!(body.get(old).is_none(), "{old}");
        }
    }

    #[test]
    fn openrouters_default_goes_to_a_fast_host_that_keeps_nothing() {
        let preset = inflect_core::find_provider_preset("openrouter").expect("preset");
        let body = request("openrouter.ai", preset.default_model);
        assert_eq!(body["reasoning"]["effort"], "none");
        assert_eq!(body["provider"]["zdr"], true);
        assert_eq!(body["provider"]["order"][0], "primeintellect");
    }

    /// Some models answer a setting they do not know with an error.
    #[test]
    fn no_other_model_or_service_gets_the_setting() {
        for (host, model) in [
            ("api.cerebras.ai", "gpt-oss-120b"),
            // These cannot do without, and answer the wish with an error.
            ("api.grok.com", "grok-4.7"),
            ("api.together.ai", "Qwen/Qwen3.5-9B"),
            ("api.groq.com", "qwen-3.8-27b"),
            ("api.openai.com", "gpt-4.1-mini"),
            ("openrouter.ai", "openai/gpt-6-luna"),
            ("api.together.ai", "deepseek/deepseek-v4.1-flash-1214"),
        ] {
            let body = request(host, model);
            for setting in ["reasoning_effort", "reasoning", "provider"] {
                assert!(body.get(setting).is_none(), "{host} {model} {setting}");
            }
        }
    }
}
