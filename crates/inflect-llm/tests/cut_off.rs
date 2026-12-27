//! What a service's answer is worth when it stopped at the token limit, or before the service said
//! that it is whole: nothing, since the end of the dictation is missing from it.
mod common;

use common::{MockAction, MockServer, sample_request};
use inflect_core::{LlmProvider, ProviderId};
use inflect_llm::{AnthropicProvider, GeminiProvider, OpenAiCompatibleProvider};
use std::time::Duration;

fn error_of(answer: &str, provider: impl FnOnce(String) -> Box<dyn LlmProvider>) -> String {
    let server = MockServer::start(vec![MockAction::Stream {
        status: 200,
        content_type: "text/event-stream".to_owned(),
        chunks: vec![(Duration::ZERO, answer.to_owned())],
    }]);
    provider(server.base_url().to_owned())
        .complete(&sample_request(Duration::from_secs(3)), &mut |_| {})
        .expect_err("half a dictation is no answer")
        .to_string()
}

#[test]
fn an_answer_cut_off_at_the_token_limit_is_an_error() {
    let id = || ProviderId::new("service");
    let openai = error_of(
        "data: {\"choices\":[{\"delta\":{\"content\":\"We should\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n",
        |url| {
            let url = format!("{url}/v1");
            Box::new(OpenAiCompatibleProvider::new(id(), url, "model", None).expect("provider"))
        },
    );
    let anthropic = error_of(
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"We should\"}}\n\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":2}}\n\ndata: {\"type\":\"message_stop\"}\n\n",
        |url| {
            Box::new(AnthropicProvider::with_base_url(id(), url, "model", "key").expect("provider"))
        },
    );
    let gemini = error_of(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"We should\"}]},\"finishReason\":\"MAX_TOKENS\"}]}\n\n",
        |url| Box::new(GeminiProvider::with_base_url(id(), url, "model", "key").expect("provider")),
    );
    for error in [openai, anthropic, gemini] {
        assert!(error.contains("cut off"), "{error}");
    }
}

/// The connection may have broken where that does not show, such as behind a proxy.
#[test]
fn an_answer_that_just_ends_is_an_error() {
    let id = || ProviderId::new("service");
    let openai = error_of(
        "data: {\"choices\":[{\"delta\":{\"content\":\"We should\"},\"finish_reason\":null}]}\n\n",
        |url| {
            let url = format!("{url}/v1");
            Box::new(OpenAiCompatibleProvider::new(id(), url, "model", None).expect("provider"))
        },
    );
    let gemini = error_of(
        "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"We should\"}]}}]}\n\n",
        |url| Box::new(GeminiProvider::with_base_url(id(), url, "model", "key").expect("provider")),
    );
    for error in [openai, gemini] {
        assert!(error.contains("before it was complete"), "{error}");
    }
}
