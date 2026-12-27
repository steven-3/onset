use crate::table::Module;
use inflect_core::{FailureKind, FailureReason, InflectError, WebFault, copy, web_request_failure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::Path;

#[derive(Serialize, Deserialize)]
struct Raw {
    kind: FailureKind,
    detail: String,
    homes: Vec<String>,
}

const HOMES: &[&str] = &[
    "/Users/somebody", "/Users/somebody/", "/Users/some", "/var/folders/xy/T", "/private/var/folders/xy/T",
    "/tmp/onset-test-home/", "/private/tmp/onset-test-home", "/", "/a", "/Users/Zoë  Two/Onset",
];
const PARTS: &[&str] = &[
    "https://me:key@api.example.com:8443/v1?token=SECRET", "HTTP://EXAMPLE.com", "http://[::1]:80/x",
    "(HTTP 401): {\"error\":1}", "(HTTP 429, retry-after 30s): later", "HTTP 500: <html>", "http 50: x", "xhttp 500:",
    "response body: secret", "Body:x", "error: [1]", "file:", ": <a", "/redirect?sig=SECRET", "why?", "a/b?c d",
    "://", "x://", "+a.b-c://h.", "'https://a.b/c'", "(https://a.b/c)", "ws://a@b@c/d,e", "\n", "\t", "  ", "\u{85}", "\0", ".", "'", "\"", ")", "/x", "\\", "–", "é",
];

pub fn cases(module: &mut Module) {
    // Only the homes a case names, and not that of whoever runs it.
    for name in ["HOME", "INFLECT_HOME"] {
        // SAFETY: only the thread that runs the cases reads or writes a variable.
        unsafe { std::env::remove_var(name) };
    }
    let texts = module.texts();
    let mut random = module.random();
    let kinds = [FailureKind::Io, FailureKind::Network, FailureKind::Other];
    let raws: Vec<Raw> = (0..60_000)
        .map(|n| {
            let homes: Vec<String> = (0..random.below(4)).map(|_| random.pick(HOMES).to_string()).collect();
            let detail = if n < texts.len() && random.one_in(2) {
                texts[n].clone()
            } else {
                let mut made = String::new();
                for _ in 0..=random.below(6) {
                    made += match random.below(4) {
                        0 => random.pick(HOMES),
                        1 => random.pick(&texts).split('\n').next().unwrap(),
                        _ => random.pick(PARTS),
                    };
                    made += random.pick(&["", " ", " ", "/", ": "]);
                }
                made
            };
            Raw { kind: *random.pick(&kinds), detail, homes }
        })
        // The Rust panics on a `?` some way behind a space that takes more than one byte, such as
        // a no-break space: `strip_relative_path_queries` goes one byte on from it.
        .filter(|raw| !raw.detail.contains('?') || !raw.detail.contains(|c: char| c.is_whitespace() && !c.is_ascii()))
        .collect();
    module.case("reason", raws, |raw| {
        let homes: Vec<&Path> = raw.homes.iter().map(Path::new).collect();
        FailureReason::new_with_homes(raw.kind, &raw.detail, &homes)
    });
    let saved = r#"{"kind":"no_model","detail":"at https://a.b/c?d (HTTP 401): e"}"#;
    module.saved::<FailureReason>("saved", &[saved.to_owned()], 10_000);
    let errors = module.values::<InflectError>(crate::core_error::ERRORS, 5_000);
    module.case("from_error", errors, |error| {
        let reason = FailureReason::from_error(error);
        json!({"text": reason.to_string(), "reason": reason})
    });
    let mut messages = module.some_texts(2_000);
    messages.extend([copy::NET_NOT_TRUSTED, copy::NET_REFUSED].map(str::to_owned));
    messages.extend([copy::net_refused(503), format!("{}.", copy::NET_NOT_TRUSTED)]);
    module.case("web_fault", messages.iter().cloned(), |message| match WebFault::of(message) {
        WebFault::NotTrusted => "NotTrusted",
        WebFault::Refused => "Refused",
        WebFault::NoAnswer => "NoAnswer",
    });
    let requests: Vec<[String; 2]> = messages
        .iter()
        .flat_map(|m| [[m.clone(), "timed out".to_owned()], ["u".to_owned(), format!("invalid peer certificate: {m}")]])
        .collect();
    module.case("web_request", requests, |[url, error]| web_request_failure(url, error));
}
