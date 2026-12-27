//! Opening the connection before there is a question: no service hears whose it is or what for.
mod common;

use common::{MockAction, MockServer};
use inflect_core::{LlmProvider, ProviderId};
use inflect_llm::{AnthropicProvider, GeminiProvider, OpenAiCompatibleProvider};
use std::time::{Duration, Instant};

type Make = fn(ProviderId, String) -> Box<dyn LlmProvider>;

#[test]
fn a_service_gets_neither_a_key_nor_a_model_before_the_question() {
    let id = || ProviderId::new("service");
    let services: [Make; 3] = [
        |id, url| {
            let key = Some("secret".to_owned());
            Box::new(OpenAiCompatibleProvider::new(id, url, "secret", key).expect("provider"))
        },
        |id, url| {
            let made = AnthropicProvider::with_base_url(id, url, "secret", "secret");
            Box::new(made.expect("provider"))
        },
        |id, url| {
            let made = GeminiProvider::with_base_url(id, url, "secret", "secret");
            Box::new(made.expect("provider"))
        },
    ];
    for service in services {
        let server = MockServer::start(vec![MockAction::Response {
            status: 404,
            content_type: "text/html".to_owned(),
            body: String::new(),
            extra_headers: Vec::new(),
        }]);
        service(id(), server.base_url().to_owned())
            .warm(Instant::now() + Duration::from_secs(3))
            .expect("any answer means that there is a connection");
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!((&*requests[0].method, &*requests[0].body), ("HEAD", ""));
        assert!(!format!("{requests:?}").contains("secret"), "{requests:?}");
    }
}
