mod common;

use common::{MockAction, MockServer, sample_request};
use inflect_core::{LlmProvider, ProviderId};
use inflect_llm::{ConnectionVerdict, GeminiProvider};
use std::time::{Duration, Instant};

#[test]
fn gemini_normal_streamed_reply_delivers_tokens_and_usage() {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![
            (
                Duration::ZERO,
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"I think \"}]}}]}\n\n".to_owned(),
            ),
            (
                Duration::from_millis(5),
                "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"we should ship it.\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":17,\"candidatesTokenCount\":5}}\n\n".to_owned(),
            ),
        ],
    }]);

    let provider = GeminiProvider::with_base_url(
        ProviderId::new("gemini"),
        server.base_url(),
        "gemini-3.5-flash-lite",
        "AIza-test-secret",
    )
    .expect("construct provider");

    let mut tokens = Vec::new();
    let resp = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |tok| {
            tokens.push(tok.to_owned());
        })
        .expect("gemini stream");

    assert_eq!(tokens, vec!["I think ", "we should ship it."]);
    assert_eq!(resp.text, "I think we should ship it.");
    assert_eq!(resp.prompt_tokens, Some(17));
    assert_eq!(resp.completion_tokens, Some(5));

    let reqs = server.requests();
    assert_eq!(reqs.len(), 1);
    assert_eq!(reqs[0].method, "POST");
    assert_eq!(
        reqs[0].target,
        "/v1beta/models/gemini-3.5-flash-lite:streamGenerateContent?alt=sse"
    );
    assert_eq!(
        reqs[0].headers.get("x-goog-api-key").map(String::as_str),
        Some("AIza-test-secret")
    );
    assert!(!reqs[0].target.contains("AIza-test-secret"));

    let body: serde_json::Value = serde_json::from_str(&reqs[0].body).expect("json body");
    assert_eq!(
        body["systemInstruction"]["parts"][0]["text"],
        "Clean up spoken filler words."
    );
    assert_eq!(
        body["contents"][0]["parts"][0]["text"],
        "um so like I think we should ship it"
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 128);
}

#[test]
fn gemini_401_and_429_and_malformed_stream_fail_cleanly() {
    let secret = "AIza-never-leak-secret";
    let server = MockServer::start(vec![
        MockAction::Response {
            status: 401,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"code\":401,\"message\":\"API key not valid\",\"status\":\"UNAUTHENTICATED\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 429,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"code\":429,\"message\":\"Resource has been exhausted\",\"status\":\"RESOURCE_EXHAUSTED\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Stream {
            status: 200,
            content_type: "text/event-stream".to_owned(),
            chunks: vec![(
                Duration::ZERO,
                "data: {not json\n\ndata: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"the rest\"}]}}]}\n\n"
                    .to_owned(),
            )],
        },
    ]);

    let provider = GeminiProvider::with_base_url(
        ProviderId::new("gemini"),
        server.base_url(),
        "gemini-3.5-flash-lite",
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

    let malformed = provider
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("a part that was lost must not go unnoticed");
    assert!(malformed.to_string().contains("malformed"), "{malformed}");
}

#[test]
fn gemini_stall_before_headers_and_midstream_expire_at_deadline() {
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
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"First \"}]}}]}\n\n".to_owned(),
                ),
                (
                    Duration::from_secs(3),
                    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"late\"}]},\"finishReason\":\"STOP\"}]}\n\n".to_owned(),
                ),
            ],
        },
    ]);

    let provider = GeminiProvider::with_base_url(
        ProviderId::new("gemini"),
        server.base_url(),
        "gemini-3.5-flash-lite",
        "AIza-test",
    )
    .expect("provider");

    let t0 = Instant::now();
    assert!(
        provider
            .complete(&sample_request(Duration::from_millis(200)), &mut |_| {})
            .is_err()
    );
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
    assert_eq!(seen, vec!["First "]);
    assert!(t1.elapsed() < Duration::from_millis(2_500));
}

#[test]
fn gemini_connection_test_and_list_models_and_https_guard() {
    assert!(
        GeminiProvider::with_base_url(
            ProviderId::new("gemini"),
            "http://generativelanguage.googleapis.com",
            "gemini-3.5-flash-lite",
            "AIza-test",
        )
        .is_err()
    );

    let server = MockServer::start(vec![
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"ok\"}]}}]}".to_owned(),
            extra_headers: vec![],
        },
        // Google Gemini often reports bad API keys as HTTP 400 with API_KEY_INVALID
        MockAction::Response {
            status: 400,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"code\":400,\"message\":\"API key not valid. Please pass a valid API key.\",\"details\":[{\"reason\":\"API_KEY_INVALID\"}]}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 404,
            content_type: "application/json".to_owned(),
            body: "{\"error\":{\"code\":404,\"message\":\"models/bad-model is not found for API version v1beta\",\"status\":\"NOT_FOUND\"}}".to_owned(),
            extra_headers: vec![],
        },
        MockAction::Response {
            status: 200,
            content_type: "application/json".to_owned(),
            body: "{\"models\":[{\"name\":\"models/gemini-3.5-flash-lite\",\"displayName\":\"Gemini 3.5 Flash-Lite\",\"supportedGenerationMethods\":[\"generateContent\"]},{\"name\":\"models/text-embedding-004\",\"displayName\":\"Embedding\",\"supportedGenerationMethods\":[\"embedContent\"]}]}".to_owned(),
            extra_headers: vec![],
        },
    ]);

    let provider = GeminiProvider::with_base_url(
        ProviderId::new("gemini"),
        server.base_url(),
        "gemini-3.5-flash-lite",
        "AIza-test",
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
    assert_eq!(models[0].id, "gemini-3.5-flash-lite");
    assert_eq!(
        models[0].display_name.as_deref(),
        Some("Gemini 3.5 Flash-Lite")
    );
}
