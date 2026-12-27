use super::update_address::address;
use crate::table::Module;
use crate::wire::Told;
use open_llm::http::{ConnectionVerdict, ValidatedBaseUrl, classify_http_verdict};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Serialize, Deserialize)]
struct Answer {
    status: u16,
    body: String,
    google: bool,
}

/// Real answers of the services to a wrong key, a wrong model and other faults.
pub const REFUSALS: &[&str] = &[
    r#"{"error":{"message":"Incorrect API key provided: sk-1.","type":"invalid_request_error","param":null,"code":"invalid_api_key"}}"#,
    r#"{"error":{"message":"The model `x` does not exist or you do not have access to it.","type":"invalid_request_error","param":null,"code":"model_not_found"}}"#,
    r#"{"error":{"code":400,"message":"API key not valid. Please pass a valid API key.","status":"INVALID_ARGUMENT","details":[{"reason":"API_KEY_INVALID"}]}}"#,
    r#"{"type":"error","error":{"type":"not_found_error","message":"model: claude-x"}}"#,
    r#"{"error":{"message":"Could not finish the message because max_tokens or model output limit was reached."}}"#,
    r#"{"error":"model 'llama' not found"}"#,
    r#"{"message":"Too many tokens per minute","code":"429"}"#,
    r#"{"detail":"Not Found"}"#,
    "<html><body>502 Bad Gateway</body></html>",
    "",
];

pub fn plain_verdict(verdict: &ConnectionVerdict) -> Value {
    let told = |detail: &str| json!({"detail": crate::wire::plain(detail)});
    match verdict {
        ConnectionVerdict::Works => json!("Works"),
        ConnectionVerdict::BadKey { detail } => json!({"BadKey": told(detail)}),
        ConnectionVerdict::WrongModel { detail } => json!({"WrongModel": told(detail)}),
        ConnectionVerdict::Unreachable { detail } => json!({"Unreachable": told(detail)}),
        ConnectionVerdict::NotAvailable { detail } => json!({"NotAvailable": told(detail)}),
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut raws: Vec<String> = (0..60_000).map(|_| address(&mut random)).collect();
    raws.extend(module.some_texts(2_000));
    // An empty name and password and no host: both refuse it, with other words.
    raws.retain(|raw| !raw.contains(":@/"));
    let places = ["https://api.openai.com/v1", " https://API.example.com/v1// ", "http://localhost:11434/v1/", "http://a.localhost.", "http://localhost./", "http://127.1/v1", "http://127.0.0.1.", "http://127.a", "http://[::1]:1/", "http://[::2]", "https://k:v@example.com", "https://example.com/v1?a=b/", "mailto:a", "file:///x", "https://"];
    raws.extend(places.map(str::to_owned));
    let good = raws.iter().filter(|raw| ValidatedBaseUrl::parse(raw).is_ok()).count();
    assert!((5_000..45_000).contains(&good), "{good} may get a key");
    module.case("base_url", raws, |raw| {
        let parsed = ValidatedBaseUrl::parse(raw).map(|base| json!([base.as_str(), base.host(), base.endpoint("//v1/messages")]));
        Told::new(parsed, Vec::new())
    });

    let mut bodies = module.some_texts(3_000);
    let refusals: Vec<String> = REFUSALS.iter().map(ToString::to_string).collect();
    let json: Vec<String> = refusals.iter().filter(|text| text.starts_with('{')).cloned().collect();
    let words = module.literals().to_vec();
    bodies.extend(crate::texts::changed_json(&json, &words, 6_000, &mut random));
    bodies.extend(refusals);
    let answers = (0..20_000).map(|_| Answer {
        status: *random.pick(&[400, 400, 404, 404, 200, 204, 299, 300, 302, 401, 403, 408, 429, 500, 503]),
        body: random.pick(&bodies).clone(),
        google: random.one_in(2),
    }).collect::<Vec<_>>();
    module.case("verdict", answers, |it| plain_verdict(&classify_http_verdict(it.status, &it.body, it.google)));
}
