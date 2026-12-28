//! The three kinds of services that take a key, whole requests against a server on this Mac.

use super::llm_http::{REFUSALS, plain_verdict};
use crate::table::Module;
use crate::texts::{Random, changed_json, literals, with_changed_copies};
use crate::wire::{BROKE, End, Reply, Server, Told, plain};
use inflect_core::{LlmProvider, LlmRequest, LlmResponse, ProviderId, Result};
use open_llm::{AnthropicProvider, ConnectionVerdict, GeminiProvider, OpenAiCompatibleProvider};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize)]
struct Work {
    base: String,
    service: String,
    model: String,
    key: String,
    system: String,
    user: String,
    max_tokens: u32,
    temperature: f32,
    timeout_ms: u64,
    /// The connection does, so that only that it did can be compared.
    breaks: bool,
}

const OPENAI: &[&str] = &[
    r#"{"id":"c","choices":[{"index":0,"delta":{"role":"assistant","content":"I think "},"finish_reason":null}]}"#,
    r#"{"choices":[{"delta":{"content":"we \u00e9 \"ship\"\n"}},{"delta":{"content":"x"}}]}"#,
    r#"{"choices":[{"delta":{"content":""},"finish_reason":null}],"usage":null}"#,
    r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
    r#"{"choices":[],"usage":{"prompt_tokens":21,"completion_tokens":6,"total_tokens":27}}"#,
];
const ANTHROPIC: &[&str] = &[
    r#"{"type":"message_start","message":{"id":"m","usage":{"input_tokens":17,"output_tokens":1}}}"#,
    r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
    r#"{"type":"ping"}"#,
    r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"I think "}}"#,
    r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hm"}}"#,
    r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"we \u00e9 \"ship\"\n"}}"#,
    r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":6}}"#,
    r#"{"type":"message_stop"}"#,
];
const GEMINI: &[&str] = &[
    r#"{"candidates":[{"content":{"role":"model","parts":[{"text":"hm","thought":true},{"text":"I think "}]}}],"usageMetadata":{"promptTokenCount":17}}"#,
    r#"{"candidates":[{"content":{"parts":[{"text":"we \u00e9 \"ship\"\n"},{"text":""}]}}]}"#,
    r#"{"candidates":[{"content":{},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":17,"candidatesTokenCount":5}}"#,
];
/// Now and then in the stream.
const ODD: &[&str] = &[
    r#"{"error":{"message":"the service is overloaded"}}"#,
    r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    r#"{"type":"error"}"#,
    r#"{"error":{}}"#,
    r#"{"choices":[{"delta":{"content":"cut"},"finish_reason":"length"}]}"#,
    r#"{"type":"message_delta","delta":{"stop_reason":"max_tokens"}}"#,
    r#"{"candidates":[{"content":{"parts":[{"text":"cut"}]},"finishReason":"MAX_TOKENS"}]}"#,
    "{not json}",
    "{}",
    "[DONE]",
    "",
];

fn stream(random: &mut Random, service: &str, changed: &[String]) -> (String, usize) {
    let good = match service { "anthropic" => ANTHROPIC, "gemini" => GEMINI, _ => OPENAI };
    let mut events: Vec<String> = good.iter().map(ToString::to_string).collect();
    if random.one_in(2) {
        match random.below(5) {
            0 => {
                let at = random.below(events.len());
                events[at] = random.pick(changed).clone();
            }
            1 => events.insert(random.below(events.len() + 1), random.pick(ODD).to_string()),
            2 => { events.remove(random.below(events.len())); }
            3 => events.truncate(random.below(events.len() + 1)),
            _ => events.insert(1, events[random.below(events.len())].clone()),
        }
    }
    if service == "openai" && !random.one_in(6) { events.push("[DONE]".to_owned()) }
    let end = *random.mostly(&["\n"], &["\r\n", "\r\r\n"]);
    let mut out = String::new();
    let mut last = 0;
    for event in events {
        if event.contains("text") || event.contains("content") { last = out.len() }
        if random.one_in(12) { out += random.pick(&[": hello", "id: 5", "retry:7", "event", "data", "nothing"]); out += end }
        if service == "anthropic" && !random.one_in(6) {
            let kind = serde_json::from_str::<Value>(&event).ok().and_then(|value| Some(value.get("type")?.as_str()?.to_owned())).unwrap_or_default();
            out += &format!("event: {kind}{end}");
        }
        // One event may come on two lines.
        let event = if random.one_in(15) { event.replacen(',', &format!(",{end}data: "), 1) } else { event };
        out += &format!("data:{}{event}{end}{end}", random.mostly(&[" "], &["", "  "]));
    }
    if random.one_in(6) { out.truncate(out.trim_end().len()) }
    (out, last)
}

fn provider(work: &Work) -> Result<Provider> {
    let id = ProviderId::new(work.service.as_str());
    let (base, model, key) = (work.base.as_str(), work.model.as_str(), work.key.as_str());
    Ok(match work.service.as_str() {
        "anthropic" => Provider::Anthropic(AnthropicProvider::with_base_url(id, base, model, key)?),
        "gemini" => Provider::Gemini(GeminiProvider::with_base_url(id, base, model, key)?),
        _ => Provider::OpenAi(OpenAiCompatibleProvider::new(id, format!("{base}/v1"), model, Some(key.to_owned()))?),
    })
}

enum Provider {
    OpenAi(OpenAiCompatibleProvider),
    Anthropic(AnthropicProvider),
    Gemini(GeminiProvider),
}

impl Provider {
    fn complete(&self, req: &LlmRequest, on_token: &mut dyn FnMut(&str)) -> Result<LlmResponse> {
        match self { Self::OpenAi(it) => it.complete(req, on_token), Self::Anthropic(it) => it.complete(req, on_token), Self::Gemini(it) => it.complete(req, on_token) }
    }

    fn warm(&self, deadline: Instant) -> Result<()> {
        match self { Self::OpenAi(it) => it.warm(deadline), Self::Anthropic(it) => it.warm(deadline), Self::Gemini(it) => it.warm(deadline) }
    }

    fn test(&self, timeout: Duration) -> ConnectionVerdict {
        match self { Self::OpenAi(it) => it.test_connection(timeout), Self::Anthropic(it) => it.test_connection(timeout), Self::Gemini(it) => it.test_connection(timeout) }
    }
}

fn work(random: &mut Random, server: &Server, texts: &[String], changed: &[Vec<String>; 3], probe: bool) -> Work {
    let which = random.below(3);
    let service = ["openai", "anthropic", "gemini"][which];
    let (body, last) = stream(random, service, &changed[which]);
    let mut reply = if probe || random.one_in(5) {
        let body = match random.below(12) {
            0 => "x".repeat(64 * 1024),
            1 => format!("{{\"error\":{{\"message\":\"{}\"}}}}", "é".repeat(40 * 1024)),
            2 => random.pick(texts).clone(),
            _ => (*random.pick(REFUSALS)).to_owned(),
        };
        let reply = Reply::new(*random.pick(&[200, 204, 302, 400, 401, 403, 404, 429, 429, 500, 503]), body);
        if random.one_in(2) { reply.header("retry-after", random.pick(&["7", "soon"])) } else { reply }
    } else {
        let mut reply = Reply::new(*random.mostly(&[200], &[201]), body);
        reply.end = *random.mostly(&[End::Chunks], &[End::Whole, End::Open]);
        reply
    };
    if reply.status == 204 { reply.body.clear(); reply.end = End::Whole }
    if random.one_in(40) && !reply.body.is_empty() { let at = random.below(reply.body.len()); reply.body[at] = 0xff }
    let mut breaks = false;
    if random.one_in(12) && reply.status < 202 && last > 0 {
        breaks = true;
        let at = random.below(last);
        reply.end = *random.pick(&[End::CutChunks(at), End::CutChunks(at), End::Cut(at)]);
    }
    let is_slow = random.one_in(60);
    reply.pieces = if is_slow { 4 } else { *random.pick(&[1, 3, 40]) };
    if is_slow { reply.pause = Duration::from_millis(100) }
    let user = random.pick(texts).clone();
    let mut model = random.mostly(&["small-1"], &["models/small-1", " a/b:c ", "", "models/", "é x"]).to_string();
    // It is part of the address there. Blood encodes it, Rust cannot send it. No model has such a name.
    if service == "gemini" && !model.is_ascii() { model = "small-2".to_owned() }
    Work {
        base: server.script(move |_, _| reply.clone()),
        service: service.to_owned(),
        model,
        key: random.mostly(&["sk-secret"], &[" sk-secret\n", " ", "", "sk-a\r\nx-more: 1", "sk\u{7f}", "sk-é"]).to_string(),
        system: if random.one_in(4) { String::new() } else { random.pick(texts).clone() },
        user,
        max_tokens: *random.pick(&[0, 1, 1024, u32::MAX]),
        temperature: *random.pick(&[0.0, 0.2, 1.0, 0.7]),
        timeout_ms: if is_slow && random.one_in(2) { 150 } else { 5_000 },
        breaks,
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let server = Server::start();
    let words: Vec<String> = ["llm.openai", "llm.anthropic", "llm.gemini"].iter().flat_map(|name| literals(name)).collect();
    let texts = with_changed_copies(words.clone(), 300, &mut random);
    let changed = [OPENAI, ANTHROPIC, GEMINI].map(|files| {
        let files: Vec<String> = files.iter().map(ToString::to_string).collect();
        changed_json(&files, &words, 1_000, &mut random)
    });
    let some: Vec<Work> = (0..2_500).map(|_| work(&mut random, &server, &texts, &changed, false)).collect();
    let ask = |work: &Work| {
        let mut tokens = Vec::new();
        let result = provider(work).and_then(|provider| provider.complete(
            &LlmRequest {
                system_prompt: work.system.clone(),
                user_prompt: work.user.clone(),
                max_tokens: work.max_tokens,
                temperature: work.temperature,
                deadline: Instant::now() + Duration::from_millis(work.timeout_ms),
            },
            &mut |token| tokens.push(token.to_owned()),
        ));
        let seen = server.seen(&work.base);
        let (value, mut said) = match result {
            Ok(it) => (json!({"text": it.text, "prompt": it.prompt_tokens, "completion": it.completion_tokens}), String::new()),
            Err(why) => (json!(null), plain(&why.to_string())),
        };
        if work.breaks && !said.is_empty() {
            tokens.clear();
            said = BROKE.to_owned();
        }
        json!({"value": value, "said": said, "tokens": tokens, "seen": seen})
    };
    let good = some.iter().filter(|work| ask(work)["value"].is_object()).count();
    assert!((700..2_200).contains(&good), "{good} answers are good");
    module.case("complete", some, ask);
    let probes: Vec<Work> = (0..500).map(|_| work(&mut random, &server, &texts, &changed, true)).collect();
    module.case("check", probes, |work| {
        let verdict = provider(work).map(|provider| plain_verdict(&provider.test(Duration::from_millis(work.timeout_ms))));
        let (value, said) = match verdict { Ok(verdict) => (verdict, String::new()), Err(why) => (json!(null), plain(&why.to_string())) };
        json!({"value": value, "said": said, "seen": server.seen(&work.base)})
    });
    let warm = |work: &Work| provider(work).and_then(|provider| provider.warm(Instant::now() + Duration::from_millis(work.timeout_ms)));
    let opened: Vec<Work> = (0..300)
        .map(|_| {
            let mut one = work(&mut random, &server, &texts, &changed, true);
            // An answer to HEAD has no body, whatever the service says.
            let reply = Reply::new(*random.pick(&[200, 204, 302, 400, 401, 403, 404, 405, 429, 500, 503]), "");
            one.base = server.script(move |_, _| reply.clone());
            if random.one_in(20) { one.timeout_ms = 0 }
            one
        })
        .collect();
    module.case("warm", opened, |work| Told::new(warm(work).map(|()| true), server.seen(&work.base)));
    let nobody = |service: &str| Work { base: "http://127.0.0.1:1".to_owned(), service: service.to_owned(), model: "m".to_owned(), key: "k".to_owned(), system: String::new(), user: String::new(), max_tokens: 0, temperature: 0.0, timeout_ms: 1_000, breaks: false };
    module.case("warm_nobody", ["openai", "anthropic", "gemini"].map(nobody), |work| plain(&warm(work).unwrap_err().to_string()));
    module.case("nobody", ["openai", "anthropic", "gemini"].map(nobody), |work| plain_verdict(&provider(work).unwrap().test(Duration::from_secs(1))));
}
