mod common;

use common::{MemorySecrets, MockAction, MockServer, sample_request};
use inflect_core::{LlmProvider, ProviderConfig, ProviderId, ProviderKind, SecretRef};
use inflect_llm::{
    ConnectionVerdict, OpenAiCompatibleProvider, build_provider, list_models, test_connection,
};
use std::time::{Duration, Instant};

#[test]
fn openai_normal_streamed_reply_delivers_tokens_and_usage() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![
            (
                Duration::ZERO,
                "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"I think \"}}]}\n\n".to_owned(),
            ),
            (
                Duration::from_millis(5),
                "data: {\"id\":\"chatcmpl-1\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"we should ship it.\"}}]}\n\n".to_owned(),
            ),
            (
                Duration::from_millis(5),
                "data: {\"id\":\"chatcmpl-1\",\"choices\":[],\"usage\":{\"prompt_tokens\":21,\"completion_tokens\":6}}\n\ndata: [DONE]\n\n".to_owned(),
            ),
        ],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("openai"),
        format!("{}/v1", server.base_url()),
        "gpt-4.1-mini",
        Some("sk-test-secret-123".to_owned()),
    )
    .expect("construct provider");

    let mut streamed = Vec::new();
    let resp = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |tok| {
            streamed.push(tok.to_owned());
        })
        .expect("streamed completion");

    assert_eq!(streamed, vec!["I think ", "we should ship it."]);
    assert_eq!(resp.text, "I think we should ship it.");
    assert_eq!(resp.prompt_tokens, Some(21));
    assert_eq!(resp.completion_tokens, Some(6));

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(reqs[0].target, "/v1/chat/completions");
    assert_eq!(
        reqs[0].headers.get("authorization").map(String::as_str),
        Some("Bearer sk-test-secret-123")
    );
    let body: serde_json::Value = serde_json::from_str(&reqs[0].body).expect("json body");
    assert_eq!(body["model"], "gpt-4.1-mini");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["role"], "user");
}

#[test]
fn openai_loopback_without_api_key_omits_authorization_header() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![(
            Duration::ZERO,
            "data: {\"choices\":[{\"delta\":{\"content\":\"Ship it.\"}}]}\n\ndata: [DONE]\n\n"
                .to_owned(),
        )],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("ollama"),
        format!("{}/v1", server.base_url()),
        "llama3.2",
        None,
    )
    .expect("construct keyless loopback provider");

    let resp = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect("completion");
    assert_eq!(resp.text, "Ship it.");
    let reqs = server.requests();
    assert!(!reqs[0].headers.contains_key("authorization"));
}

#[test]
fn openai_401_returns_error_without_leaking_key() {
    let secret = "sk-super-secret-do-not-leak";
    let server = MockServer::start(vec![MockAction::Response {
        status: 401,
        content_type: "application/json".to_owned(),
        body: "{\"error\":{\"message\":\"Invalid API key\",\"type\":\"invalid_request_error\"}}"
            .to_owned(),
        extra_headers: vec![],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("openai"),
        format!("{}/v1", server.base_url()),
        "gpt-4.1-mini",
        Some(secret.to_owned()),
    )
    .expect("provider");

    let debug_str = format!("{provider:?}");
    assert!(!debug_str.contains(secret));

    let err = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("401 must fail");
    let msg = err.to_string();
    assert!(
        msg.contains("401") || msg.to_ascii_lowercase().contains("auth"),
        "msg={msg}"
    );
    assert!(!msg.contains(secret));
}

#[test]
fn openai_429_returns_rate_limit_error() {
    let server = MockServer::start(vec![MockAction::Response {
        status: 429,
        content_type: "application/json".to_owned(),
        body: "{\"error\":{\"message\":\"Rate limit exceeded\"}}".to_owned(),
        extra_headers: vec![("Retry-After".to_owned(), "2".to_owned())],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("groq"),
        format!("{}/v1", server.base_url()),
        "llama-3.3-70b-versatile",
        Some("gsk-test".to_owned()),
    )
    .expect("provider");

    let err = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("429 must fail");
    assert!(err.to_string().contains("429"));
}

#[test]
fn openai_malformed_stream_returns_error() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![(
            Duration::ZERO,
            "data: {not valid json}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"the rest\"}}]}\n\ndata: [DONE]\n\n"
                .to_owned(),
        )],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("openai"),
        format!("{}/v1", server.base_url()),
        "gpt-4.1-mini",
        None,
    )
    .expect("provider");

    let err = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("a part that was lost must not go unnoticed");
    assert!(err.to_string().contains("malformed"), "{err}");
}

#[test]
fn openai_stall_before_headers_aborts_at_deadline() {
    let server = MockServer::start(vec![MockAction::StallBeforeHeaders {
        delay: Duration::from_secs(3),
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("openai"),
        format!("{}/v1", server.base_url()),
        "gpt-4.1-mini",
        None,
    )
    .expect("provider");

    let start = Instant::now();
    let err = provider
        .complete(&sample_request(Duration::from_millis(200)), &mut |_| {})
        .expect_err("stalled server must time out");
    let elapsed = start.elapsed();

    assert!(
        elapsed < Duration::from_millis(2_500),
        "took too long: {elapsed:?}, err={err}"
    );
}

#[test]
fn openai_deadline_mid_stream_stops_generation_and_errors() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![
            (
                Duration::ZERO,
                "data: {\"choices\":[{\"delta\":{\"content\":\"First \"}}]}\n\n".to_owned(),
            ),
            (
                Duration::from_secs(3),
                "data: {\"choices\":[{\"delta\":{\"content\":\"too late\"}}]}\n\ndata: [DONE]\n\n"
                    .to_owned(),
            ),
        ],
    }]);

    let provider = OpenAiCompatibleProvider::new(
        ProviderId::new("openai"),
        format!("{}/v1", server.base_url()),
        "gpt-4.1-mini",
        None,
    )
    .expect("provider");

    let mut seen = Vec::new();
    let start = Instant::now();
    let err = provider
        .complete(&sample_request(Duration::from_millis(220)), &mut |tok| {
            seen.push(tok.to_owned());
        })
        .expect_err("mid-stream stall must fail at deadline");
    let elapsed = start.elapsed();

    assert_eq!(seen, vec!["First "]);
    assert!(
        elapsed < Duration::from_millis(2_500),
        "took too long: {elapsed:?}, err={err}"
    );
}

#[test]
fn openai_rejects_plain_http_for_non_loopback_hosts() {
    let err = OpenAiCompatibleProvider::new(
        ProviderId::new("custom"),
        "http://api.openai.com/v1",
        "gpt-4.1-mini",
        Some("sk-test".to_owned()),
    )
    .expect_err("plain HTTP to remote host must fail");
    assert!(err.to_string().to_ascii_lowercase().contains("https"));

    let err_lan = OpenAiCompatibleProvider::new(
        ProviderId::new("lan"),
        "http://192.168.1.20:11434/v1",
        "llama3.2",
        None,
    )
    .expect_err("plain HTTP to LAN IP must fail");
    assert!(err_lan.to_string().to_ascii_lowercase().contains("https"));

    assert!(
        OpenAiCompatibleProvider::new(
            ProviderId::new("local-v4"),
            "http://127.0.0.1:11434/v1",
            "llama3.2",
            None,
        )
        .is_ok()
    );
    assert!(
        OpenAiCompatibleProvider::new(
            ProviderId::new("local-name"),
            "http://localhost:11434/v1",
            "llama3.2",
            None,
        )
        .is_ok()
    );
    assert!(
        OpenAiCompatibleProvider::new(
            ProviderId::new("local-v6"),
            "http://[::1]:11434/v1",
            "llama3.2",
            None,
        )
        .is_ok()
    );
    assert!(
        OpenAiCompatibleProvider::new(
            ProviderId::new("remote-https"),
            "https://api.cerebras.ai/v1",
            "qwen-3.8-27b",
            Some("csk-test".to_owned()),
        )
        .is_ok()
    );
}

#[test]
fn openai_connection_test_and_list_models_and_factory() {
    let server = MockServer::start(vec![
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"choices\":[{\"message\":{\"content\":\"ok\"}}]}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 401,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"message\":\"Invalid key\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 404,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"code\":\"model_not_found\",\"message\":\"The model `nope` does not exist\"}}"
                .to_owned(),
            extra_headers: vec![],
        },
        // What a model that thinks first says to a probe of one token.
        MockAction::Response {
            status: 400,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"message\":\"Could not finish the message because max_tokens or model output limit was reached. Please try again with higher max_tokens.\"}}"
                .to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"data\":[{\"id\":\"gpt-4.1-mini\"},{\"id\":\"gpt-4.1-nano\"}]}".to_owned(),
            extra_headers: vec![],
        },
    ]);

    let secrets = MemorySecrets::with(&[("provider.openai", "sk-test-key")]);
    let cfg = ProviderConfig {
        id: ProviderId::new("openai"),
        name: "OpenAI".to_owned(),
        kind: ProviderKind::OpenAiCompatible {
            base_url: format!("{}/v1", server.base_url()),
            model: "gpt-4.1-mini".to_owned(),
            key: Some(SecretRef::new("provider.openai")),
        },
    };

    assert_eq!(
        test_connection(&cfg, &secrets, Duration::from_secs(2)),
        ConnectionVerdict::Works
    );
    assert!(matches!(
        test_connection(&cfg, &secrets, Duration::from_secs(2)),
        ConnectionVerdict::BadKey { .. }
    ));
    assert!(matches!(
        test_connection(&cfg, &secrets, Duration::from_secs(2)),
        ConnectionVerdict::WrongModel { .. }
    ));
    assert_eq!(
        test_connection(&cfg, &secrets, Duration::from_secs(2)),
        ConnectionVerdict::Works
    );

    let models = list_models(&cfg, &secrets, Duration::from_secs(2)).expect("list models");
    assert_eq!(models.len(), 2);
    assert_eq!(models[0].id, "gpt-4.1-mini");
    assert_eq!(models[1].id, "gpt-4.1-nano");

    // Missing secret in store fails build_provider clearly
    let empty_secrets = MemorySecrets::default();
    let missing_err = build_provider(&cfg, &empty_secrets)
        .err()
        .expect("missing secret must fail");
    assert!(!missing_err.to_string().is_empty());
    assert!(matches!(
        test_connection(&cfg, &empty_secrets, Duration::from_secs(2)),
        ConnectionVerdict::BadKey { .. }
    ));

    // Unreachable port returns Unreachable verdict
    let dead_cfg = ProviderConfig {
        id: ProviderId::new("dead"),
        name: "Dead".to_owned(),
        kind: ProviderKind::OpenAiCompatible {
            base_url: "http://127.0.0.1:1/v1".to_owned(),
            model: "local-model".to_owned(),
            key: None,
        },
    };
    assert!(matches!(
        test_connection(&dead_cfg, &empty_secrets, Duration::from_millis(500)),
        ConnectionVerdict::Unreachable { .. }
    ));
}
