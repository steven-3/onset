mod common;

use common::{MockAction, MockServer, sample_request};
use inflect_core::{LlmProvider, ProviderId};
use inflect_llm::{AnthropicProvider, ConnectionVerdict};
use std::time::{Duration, Instant};

#[test]
fn anthropic_normal_streamed_reply_delivers_tokens_and_usage() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![
            (
                Duration::ZERO,
                "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"usage\":{\"input_tokens\":19,\"output_tokens\":1}}}\n\n".to_owned(),
            ),
            (
                Duration::ZERO,
                "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n".to_owned(),
            ),
            (
                Duration::ZERO,
                "event: ping\ndata: {\"type\":\"ping\"}\n\n".to_owned(),
            ),
            (
                Duration::from_millis(5),
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"I think \"}}\n\n".to_owned(),
            ),
            (
                Duration::from_millis(5),
                "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"we should ship it.\"}}\n\n".to_owned(),
            ),
            (
                Duration::ZERO,
                "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
            ),
        ],
    }]);

    let provider = AnthropicProvider::with_base_url(
        ProviderId::new("anthropic"),
        server.base_url(),
        "claude-haiku-5-5",
        "sk-ant-test-secret",
    )
    .expect("construct provider");

    let mut tokens = Vec::new();
    let resp = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |tok| {
            tokens.push(tok.to_owned());
        })
        .expect("anthropic stream");

    assert_eq!(tokens, vec!["I think ", "we should ship it."]);
    assert_eq!(resp.text, "I think we should ship it.");
    assert_eq!(resp.prompt_tokens, Some(19));
    assert_eq!(resp.completion_tokens, Some(7));

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].target, "/v1/messages");
    assert_eq!(
        reqs[0].headers.get("x-api-key").map(String::as_str),
        Some("sk-ant-test-secret")
    );
    assert_eq!(
        reqs[0].headers.get("anthropic-version").map(String::as_str),
        Some("2026-10-21")
    );
    let body: serde_json::Value = serde_json::from_str(&reqs[0].body).expect("json body");
    assert_eq!(body["model"], "claude-haiku-5-5");
    assert_eq!(body["stream"], true);
    assert_eq!(body["max_tokens"], 128);
    assert!(body.get("temperature").is_none());
    assert_eq!(body["system"], "Clean up spoken filler words.");
}

#[test]
fn anthropic_401_and_429_and_midstream_error_fail_cleanly() {
    let secret = "sk-ant-never-leak-this";
    let server = MockServer::start(vec![
        MockAction::Response {
            status: 401,
            content_type: "application/json".to_owned(),
            body: "{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"invalid x-api-key\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 429,
            content_type: "application/json".to_owned(),
            body: "{\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"rate limit exceeded\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Stream {
            status: 200,
            content_type: "text/event-stream".to_owned(),
            chunks: vec![(
                Duration::ZERO,
                "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n".to_owned(),
            )],
        },
    ]);

    let provider = AnthropicProvider::with_base_url(
        ProviderId::new("anthropic"),
        server.base_url(),
        "claude-haiku-5-5",
        secret,
    )
    .expect("provider");

    assert!(!format!("{provider:?}").contains(secret));

    let err401 = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("401");
    assert!(err401.to_string().contains("401"));
    assert!(!err401.to_string().contains(secret));

    let err429 = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("429");
    assert!(err429.to_string().contains("429"));

    let err_stream = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("mid-stream error event");
    assert!(
        err_stream
            .to_string()
            .to_ascii_lowercase()
            .contains("overloaded")
    );
}

#[test]
fn anthropic_malformed_stream_returns_error() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![(
            Duration::ZERO,
            "event: content_block_delta\ndata: {broken-json\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"the rest\"}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
                .to_owned(),
        )],
    }]);

    let provider = AnthropicProvider::with_base_url(
        ProviderId::new("anthropic"),
        server.base_url(),
        "claude-haiku-5-5",
        "sk-ant-test",
    )
    .expect("provider");

    let err = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("a part that was lost must not go unnoticed");
    assert!(err.to_string().contains("malformed"), "{err}");
}

#[test]
fn anthropic_stall_before_headers_and_midstream_expire_at_deadline() {
    let server = MockServer::start(vec![
        MockAction::StallBeforeHeaders {
            delay: Duration::from_secs(3),
        },
        MockAction::Stream {
            status: 200,
            content_type: "text/event-stream".to_owned(),
            chunks: vec![
                (
                    Duration::ZERO,
                    "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Part \"}}\n\n".to_owned(),
                ),
                (
                    Duration::from_secs(3),
                    "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n".to_owned(),
                ),
            ],
        },
    ]);

    let provider = AnthropicProvider::with_base_url(
        ProviderId::new("anthropic"),
        server.base_url(),
        "claude-haiku-5-5",
        "sk-ant-test",
    )
    .expect("provider");

    let t0 = Instant::now();
    assert!(
        provider
            .complete(&sample_request(Duration::from_millis(200)), &mut |_| {})
            .is_err()
    );
    // The server would hang for 3 s. Less than that is the deadline, also on a busy machine.
    assert!(t0.elapsed() < Duration::from_millis(2_500));

    let mut seen = Vec::new();
    let t1 = Instant::now();
    assert!(
        provider
            .complete(&sample_request(Duration::from_millis(220)), &mut |tok| {
                seen.push(tok.to_owned());
            })
            .is_err()
    );
    assert_eq!(seen, vec!["Part "]);
    assert!(t1.elapsed() < Duration::from_millis(2_500));
}

#[test]
fn anthropic_connection_test_and_list_models_and_https_guard() {
    assert!(
        AnthropicProvider::with_base_url(
            ProviderId::new("anthropic"),
            "http://api.anthropic.com",
            "claude-haiku-5-5",
            "sk-ant-test",
        )
        .is_err()
    );

    let server = MockServer::start(vec![
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"id\":\"msg_1\",\"content\":[{\"type\":\"text\",\"text\":\"ok\"}]}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 401,
            content_type: "application/json".to_owned(),
            body: "{\"type\":\"error\",\"error\":{\"type\":\"authentication_error\",\"message\":\"bad key\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 404,
            content_type: "application/json".to_owned(),
            body: "{\"type\":\"error\",\"error\":{\"type\":\"not_found_error\",\"message\":\"model: nope\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"data\":[{\"id\":\"claude-haiku-5-5\",\"display_name\":\"Claude Haiku 5.5\"}]}".to_owned(),
            extra_headers: vec![],
        },
    ]);

    let provider = AnthropicProvider::with_base_url(
        ProviderId::new("anthropic"),
        server.base_url(),
        "claude-haiku-5-5",
        "sk-ant-test",
    )
    .expect("provider");

    assert_eq!(
        provider.test_connection(Duration::from_secs(2)),
        ConnectionVerdict::Works
    );
    assert!(matches!(
        provider.test_connection(Duration::from_secs(2)),
        ConnectionVerdict::BadKey { .. }
    ));
    assert!(matches!(
        provider.test_connection(Duration::from_secs(2)),
        ConnectionVerdict::WrongModel { .. }
    ));

    let models = provider
        .list_models(Duration::from_secs(2))
        .expect("list models");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "claude-haiku-5-5");
    assert_eq!(models[0].display_name.as_deref(), Some("Claude Haiku 5.5"));
}
