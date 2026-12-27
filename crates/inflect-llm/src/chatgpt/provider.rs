//! Requests to the Responses API on the user's ChatGPT plan.

use super::ChatGptAccount;
use super::failure::Failure;
use super::oauth::{as_code, describe};
use crate::http::{
    ConnectionVerdict, ERROR_BODY_LIMIT, elapsed_ms_u32, map_transport_error, read_bounded_string,
    read_sse_events, remaining_or_expired,
};
use inflect_core::{
    InflectError, LlmCancel, LlmProvider, LlmRequest, LlmResponse, ProviderId, Result,
};
use serde::{Deserialize, Serialize};
use std::io::{BufReader, Read};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// A connection used this recently is still open.
const SURELY_OPEN: Duration = Duration::from_secs(30);
const MODEL_LIST_BYTES: usize = 8 * 1024 * 1024;
/// A first request over a new connection takes longer than a dictation may wait.
const TEST_LIMIT: Duration = Duration::from_secs(20);

/// The least thinking a model takes. GPT-6 Luna takes none, others answer that with an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effort {
    None,
    Low,
    /// Leaves it to the model.
    Unsaid,
}

impl Effort {
    fn name(self) -> Option<&'static str> {
        match self {
            Self::None => Some("none"),
            Self::Low => Some("low"),
            Self::Unsaid => None,
        }
    }

    fn next(self) -> Option<Self> {
        match self {
            Self::None => Some(Self::Low),
            Self::Low => Some(Self::Unsaid),
            Self::Unsaid => None,
        }
    }
}

pub struct ChatGptProvider {
    id: ProviderId,
    model: String,
    account: Arc<ChatGptAccount>,
}

/// Has every token of the account within reach, and names none of it.
impl std::fmt::Debug for ChatGptProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatGptProvider")
            .field("id", &self.id)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

impl ChatGptProvider {
    pub fn new(
        id: ProviderId,
        model: impl Into<String>,
        account: Arc<ChatGptAccount>,
    ) -> Result<Self> {
        let model = model.into().trim().to_owned();
        if model.is_empty() {
            return Err(InflectError::Llm("model name must not be empty".to_owned()));
        }
        Ok(Self { id, model, account })
    }

    /// Asks for one word. Also ends a pause after a usage limit, when there is room again.
    pub fn test_connection(&self, timeout: Duration) -> ConnectionVerdict {
        let request = LlmRequest {
            system_prompt: "Reply with the word OK.".to_owned(),
            user_prompt: "OK?".to_owned(),
            max_tokens: 0,
            temperature: 0.0,
            deadline: Instant::now() + timeout.max(TEST_LIMIT),
        };
        match self.ask(&request, &LlmCancel::new(), &mut |_| {}) {
            Ok(_) => {
                self.account.lock().pause = None;
                ConnectionVerdict::Works
            }
            Err(failure) => failure.verdict(),
        }
    }

    fn ask(
        &self,
        req: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> std::result::Result<LlmResponse, Failure> {
        let started = Instant::now();
        let mut token = self.account.access_token(req.deadline, None)?;
        let mut renewed = false;
        let mut effort = self
            .account
            .lock()
            .efforts
            .get(&self.model)
            .copied()
            .unwrap_or(Effort::None);
        loop {
            if cancel.is_cancelled() {
                return Err(Failure::Cancelled);
            }
            let refusal = match self.send(req, &token, effort)? {
                Sent::Answer(body) => {
                    let mut response = self.read(body, req.deadline, cancel, on_token)?;
                    response.infer_ms = elapsed_ms_u32(started);
                    return Ok(response);
                }
                Sent::Refused(refusal) => refusal,
            };
            if refusal.status == 401 && !renewed {
                renewed = true;
                token = self.account.access_token(req.deadline, Some(&token))?;
                continue;
            }
            if refusal.status == 400
                && refusal.is_about("reasoning")
                && let Some(next) = effort.next()
            {
                effort = next;
                self.account
                    .lock()
                    .efforts
                    .insert(self.model.clone(), effort);
                continue;
            }
            let failure = refusal.failure(&self.model);
            self.account.pause(&failure);
            return Err(failure);
        }
    }

    fn send(
        &self,
        req: &LlmRequest,
        token: &str,
        effort: Effort,
    ) -> std::result::Result<Sent, Failure> {
        let body = serde_json::to_string(&Payload {
            model: &self.model,
            instructions: Some(req.system_prompt.as_str()).filter(|text| !text.is_empty()),
            input: [Message {
                role: "user",
                content: &req.user_prompt,
            }],
            reasoning: effort.name().map(|effort| Reasoning { effort }),
            store: false,
            stream: true,
        })
        .map_err(|_| Failure::Refused("the request could not be written".to_owned()))?;
        let mut answer = self
            .account
            .api
            .post(self.account.api_base.endpoint("responses"))
            .config()
            .timeout_global(Some(remaining_or_expired(req.deadline)?))
            .build()
            .header("content-type", "application/json")
            .header("accept", "text/event-stream")
            .header("authorization", format!("Bearer {token}"))
            .send(&body)
            .map_err(|error| map_transport_error(error, req.deadline))?;
        let status = answer.status().as_u16();
        if (200..300).contains(&status) {
            return Ok(Sent::Answer(answer.into_body()));
        }
        let request = answer
            .headers()
            .get("x-request-id")
            .and_then(|id| id.to_str().ok())
            .map(ToOwned::to_owned);
        let body = read_bounded_string(answer.body_mut(), ERROR_BODY_LIMIT);
        let error = serde_json::from_str::<ErrorBody>(&body)
            .ok()
            .and_then(|body| body.error);
        Ok(Sent::Refused(Refusal {
            status,
            request,
            code: error
                .as_ref()
                .and_then(|error| code_of(error.code.as_ref())),
            param: error.and_then(|error| code_of(error.param.as_ref())),
        }))
    }

    /// The whole answer, once OpenAI said that it is whole.
    fn read(
        &self,
        body: ureq::Body,
        deadline: Instant,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> std::result::Result<LlmResponse, Failure> {
        let mut reader = BufReader::new(body.into_reader());
        let mut text = String::new();
        let mut usage = None;
        // The end of the answer: `None` until its last event came.
        let mut end: Option<std::result::Result<(), Failure>> = None;
        read_sse_events(&mut reader, deadline, &mut |event| {
            if cancel.is_cancelled() {
                end = Some(Err(Failure::Cancelled));
                return Ok(ControlFlow::Break(()));
            }
            let event: Event = serde_json::from_str(event.data.trim()).map_err(|_| {
                InflectError::Llm("ChatGPT sent an unreadable piece of an answer".to_owned())
            })?;
            match event.kind.as_str() {
                "response.output_text.delta" => {
                    let delta = event.delta.unwrap_or_default();
                    if !delta.is_empty() {
                        on_token(&delta);
                        text.push_str(&delta);
                    }
                    return Ok(ControlFlow::Continue(()));
                }
                "response.completed" => {
                    usage = event.response.and_then(|response| response.usage);
                    end = Some(Ok(()));
                }
                "response.incomplete" => {
                    let reason = event
                        .response
                        .and_then(|response| response.incomplete_details)
                        .and_then(|details| details.reason);
                    end = Some(Err(match reason.as_deref() {
                        Some("max_output_tokens") => Failure::CutOff,
                        _ => Failure::Refused("ChatGPT did not complete the answer".to_owned()),
                    }));
                }
                "response.failed" | "error" => {
                    let error = event
                        .response
                        .and_then(|response| response.error)
                        .or(event.error);
                    let code = error
                        .and_then(|error| code_of(error.code.as_ref()))
                        .or_else(|| code_of(event.code.as_ref()));
                    let refusal = Refusal {
                        status: 200,
                        request: None,
                        code,
                        param: None,
                    };
                    end = Some(Err(refusal.failure(&self.model)));
                }
                _ => return Ok(ControlFlow::Continue(())),
            }
            Ok(ControlFlow::Break(()))
        })?;
        match end {
            Some(Ok(())) => {}
            Some(Err(failure)) => {
                self.account.pause(&failure);
                return Err(failure);
            }
            None => {
                return Err(Failure::Unreachable(
                    "the answer stopped before it was complete".to_owned(),
                ));
            }
        }
        // The connection can be used again once the last bytes are read. The dictation does not
        // wait for them.
        let account = Arc::clone(&self.account);
        let _ = thread::Builder::new()
            .name("inflect-chatgpt-drain".to_owned())
            .spawn(move || {
                if finish_reading(&mut reader, ERROR_BODY_LIMIT) {
                    account.lock().last_used = Some(Instant::now());
                }
            });
        if text.trim().is_empty() {
            return Err(Failure::Refused("ChatGPT wrote no text".to_owned()));
        }
        Ok(LlmResponse {
            text,
            infer_ms: 0,
            prompt_tokens: usage.as_ref().and_then(|usage| usage.input_tokens),
            completion_tokens: usage.and_then(|usage| usage.output_tokens),
        })
    }
}

impl LlmProvider for ChatGptProvider {
    fn id(&self) -> &ProviderId {
        &self.id
    }

    fn warm(&self, deadline: Instant) -> Result<()> {
        self.account.prepare(deadline)
    }

    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        self.complete_cancellable(req, &LlmCancel::new(), on_token)
    }

    fn complete_cancellable(
        &self,
        req: &LlmRequest,
        cancel: &LlmCancel,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<LlmResponse> {
        let paused = self.account.lock().paused();
        if let Some(failure) = paused {
            return Err(failure.into());
        }
        Ok(self.ask(req, cancel, on_token)?)
    }
}

/// Opens a connection, unless one is surely open, by asking for the list of models. That also shows
/// whether OpenAI still takes the token, while there is time to renew it.
pub(super) fn connect(
    account: &Arc<ChatGptAccount>,
    deadline: Instant,
) -> std::result::Result<(), Failure> {
    let token = account.access_token(deadline, None)?;
    let used = account.lock().last_used;
    if used.is_some_and(|used| used.elapsed() < SURELY_OPEN) {
        return Ok(());
    }
    let answer = account
        .api
        .get(account.api_base.endpoint("models"))
        .config()
        .timeout_global(Some(remaining_or_expired(deadline)?))
        .max_idle_age(SURELY_OPEN)
        .build()
        .header("authorization", format!("Bearer {token}"))
        .call()
        .map_err(|error| map_transport_error(error, deadline))?;
    let status = answer.status().as_u16();
    if finish_reading(&mut answer.into_body().into_reader(), MODEL_LIST_BYTES) {
        account.lock().last_used = Some(Instant::now());
    }
    if status == 401 {
        account.access_token(deadline, Some(&token))?;
    }
    Ok(())
}

/// Reads and forgets the rest of an answer. Whether its end came within `limit` bytes.
fn finish_reading(reader: &mut impl Read, limit: usize) -> bool {
    let mut part = [0u8; 8 * 1024];
    let mut total = 0;
    while total <= limit {
        match reader.read(&mut part) {
            Ok(0) => return true,
            Ok(read) => total += read,
            Err(_) => return false,
        }
    }
    false
}

enum Sent {
    Answer(ureq::Body),
    Refused(Refusal),
}

struct Refusal {
    status: u16,
    request: Option<String>,
    code: Option<String>,
    param: Option<String>,
}

impl Refusal {
    fn is_about(&self, field: &str) -> bool {
        self.param
            .as_ref()
            .is_some_and(|param| param.starts_with(field))
    }

    fn failure(&self, model: &str) -> Failure {
        let detail = || {
            describe(
                "ChatGPT",
                self.status,
                self.code.as_deref(),
                self.request.as_deref(),
            )
        };
        match (self.code.as_deref().unwrap_or_default(), self.status) {
            ("subscription_sharing_usage_limit_exceeded", _) => Failure::LimitReached,
            ("subscription_sharing_user_not_eligible", _) => Failure::NotEligible,
            (
                "subscription_sharing_usage_unavailable" | "subscription_sharing_user_unavailable",
                _,
            )
            | (_, 429 | 500..=599) => Failure::Unreachable(detail()),
            ("model_not_found", _) => Failure::WrongModel(no_model(model)),
            (_, 400 | 403 | 404) if self.is_about("model") => Failure::WrongModel(no_model(model)),
            _ => Failure::Refused(detail()),
        }
    }
}

fn no_model(model: &str) -> String {
    format!("Your ChatGPT plan has no model named {model}.")
}

fn code_of(value: Option<&serde_json::Value>) -> Option<String> {
    let code = as_code(value?.as_str()?);
    (!code.is_empty()).then_some(code)
}

#[derive(Serialize)]
struct Payload<'a> {
    model: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<&'a str>,
    input: [Message<'a>; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning: Option<Reasoning>,
    store: bool,
    stream: bool,
}

#[derive(Serialize)]
struct Message<'a> {
    role: &'static str,
    content: &'a str,
}

#[derive(Serialize)]
struct Reasoning {
    effort: &'static str,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: Option<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    code: Option<serde_json::Value>,
    param: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    delta: Option<String>,
    response: Option<EventResponse>,
    error: Option<ErrorDetail>,
    code: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct EventResponse {
    error: Option<ErrorDetail>,
    incomplete_details: Option<Incomplete>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
struct Incomplete {
    reason: Option<String>,
}

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<u32>,
    output_tokens: Option<u32>,
}
