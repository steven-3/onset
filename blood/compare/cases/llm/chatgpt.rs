//! The ChatGPT plan: what is kept of a sign-in, the check of an ID token, the page and the way back
//! from the browser, and whole requests against a made-up OpenAI. The sign-in from start to end is
//! in the tests of both sides.

use super::llm_http::plain_verdict;
use crate::table::Module;
use crate::texts::{Random, changed_json, literals, with_changed_copies};
use crate::wire::{BROKE, End, Reply, Server, plain};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use inflect_core::{LlmProvider, LlmRequest, ProviderId, Result, SecretRef, SecretStore};
use open_llm::chatgpt::id_token::{Expected, KeySet, validate};
use open_llm::chatgpt::oauth::{Attempt, OAuth, TokenError, as_code, describe, error_code};
use open_llm::chatgpt::record::{Account, Record, Tokens, now};
use open_llm::{ChatGptAccount, ChatGptEndpoints, ChatGptProvider, ChatGptState};
use ring::rand::SystemRandom;
use ring::signature::{KeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const RECORDS: &[&str] = &[
    r#"{"host_id":"urn:uuid:1","unfinished_client":null,"account":{"client_id":"oaiapp_1","issuer":"https://auth.openai.com","subject":"user-1","email":"a@example.com","session":{"Active":{"id_token":"a.b.c","access_token":"access-secret","refresh_token":"refresh-secret","scopes":["openid","chatgpt.tokens.use.direct"],"saved_at":1767000000,"expires_in":3600,"earliest_refresh_at":1767003000}}}}"#,
    r#"{"host_id":"urn:uuid:1","unfinished_client":"oaiapp_2","account":{"client_id":"x","issuer":"i","subject":"s","email":null,"session":{"Ended":{"id_token":"a.b.c"}}}}"#,
    r#"{"host_id":"urn:uuid:1","account":{"client_id":"x","issuer":"i","subject":"s","session":"SignedOut"}}"#,
    r#"{"host_id":"urn:uuid:1"}"#,
];

/// Seconds that `ago` and `in_time` are away from now, far enough from every limit that a second more
/// changes nothing.
#[derive(Serialize, Deserialize)]
struct Age { ago: i64, expires_in: u64, refresh: bool, earliest_in: Option<i64> }

fn at(seconds_from_now: i64) -> u64 { now().saturating_add_signed(seconds_from_now) }

#[derive(Clone, Serialize, Deserialize)]
struct Check { token: String, keys: String, issuer: String, client_id: String, nonce: String }

struct Signer { pair: RsaKeyPair, n: String }

fn signer(bits: &str) -> Signer {
    let made = Command::new("/usr/bin/openssl").args(["genpkey", "-algorithm", "RSA", "-outform", "DER", "-pkeyopt", &format!("rsa_keygen_bits:{bits}")]).output().unwrap();
    let read = |bytes: &[u8]| RsaKeyPair::from_pkcs8(bytes).or_else(|_| RsaKeyPair::from_der(bytes));
    let pair = read(&made.stdout).expect("a key of openssl");
    let public = pair.public_key();
    // After the heads of the sequence and of the number, which starts with a 0.
    let n = b64(&public.as_ref()[9..9 + public.modulus_len()]);
    Signer { pair, n }
}

fn b64(bytes: &[u8]) -> String { URL_SAFE_NO_PAD.encode(bytes) }

fn check(random: &mut Random, signers: &[Signer], claims: &[String], headers: &[String], sets: &[String]) -> Check {
    let which = random.below(signers.len());
    let signer = &signers[which];
    let base = now();
    let header = if random.one_in(5) { random.pick(headers).clone() } else { r#"{"alg":"RS256","kid":"key-1"}"#.to_owned() };
    let mut claim = if random.one_in(2) { random.pick(claims).clone() } else { claims[random.below(3)].clone() };
    for (word, value) in [("1767000001", base - 5), ("1767000002", base + 3600), ("1767000003", base - 600), ("1767000004", base + 600), ("1767000005", base - 30), ("1767000006", base + 30)] {
        claim = claim.replace(word, &value.to_string());
    }
    let signed = format!("{}.{}", b64(header.as_bytes()), b64(claim.as_bytes()));
    let mut proof = vec![0; signer.pair.public().modulus_len()];
    signer.pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), signed.as_bytes(), &mut proof).unwrap();
    let mut keys = if random.one_in(3) { random.pick(sets).clone() } else { sets[0].clone() };
    keys = keys.replace("{n}", &signer.n).replace("{other}", &signers[(which + 1) % signers.len()].n);
    let mut token = format!("{signed}.{}", b64(&proof));
    if random.one_in(6) {
        match random.below(6) {
            0 => { proof[random.below(200)] ^= 1; token = format!("{signed}.{}", b64(&proof)); }
            1 => token += random.pick(&["=", ".", "A", ".a", "\n"]),
            2 => { token.truncate(random.below(token.len())); }
            3 => { let place = random.below(token.len()); token.replace_range(place..=place, random.pick(&["A", ".", "-", "+", "_"])); }
            4 => token = format!("{signed}."),
            _ => { proof.pop(); token = format!("{signed}.{}", b64(&proof)); }
        }
    }
    Check { token, keys, issuer: "https://auth.openai.com".to_owned(), client_id: "oaiapp_1".to_owned(), nonce: "n-1".to_owned() }
}

#[derive(Serialize, Deserialize)]
struct Page { client_id: String, text: String, state: String, account: Option<Account>, ask_again: bool }

#[derive(Serialize, Deserialize)]
struct Shown { who: String, status: u16, code: Option<String>, request: Option<String> }

fn wrong(error: &TokenError) -> Value {
    match error {
        TokenError::Unusable => json!("Unusable"),
        TokenError::InvalidClient => json!("InvalidClient"),
        TokenError::Other(why) => json!(plain(&inflect_core::InflectError::from(why.clone()).to_string())),
    }
}

/// When it came depends on the clock.
fn timeless(tokens: std::result::Result<Tokens, TokenError>) -> Value {
    match tokens {
        Ok(mut tokens) => { tokens.saved_at = 0; json!(tokens) }
        Err(why) => wrong(&why),
    }
}

#[derive(Serialize, Deserialize)]
struct Trip { base: String, what: String, text: String, before: Tokens }

/// Every account reads the same record, whatever was written: the name of the secret is the record.
struct Written;

impl SecretStore for Written {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> { Ok(Some(key.as_str().to_owned())) }
    fn set(&self, _: &SecretRef, _: &str) -> Result<()> { Ok(()) }
    fn delete(&self, _: &SecretRef) -> Result<()> { Ok(()) }
}

#[derive(Serialize, Deserialize)]
struct Work { base: String, record: String, lock_file: String, model: String, system: String, user: String, steps: Vec<String> }

const EVENTS: &[&str] = &[
    r#"{"type":"response.created","response":{"error":null}}"#,
    r#"{"type":"response.output_text.delta","delta":"I think "}"#,
    r#"{"type":"response.output_text.delta","delta":""}"#,
    r#"{"type":"response.output_text.delta","delta":"we \u00e9 \"ship\"\n"}"#,
    r#"{"type":"response.completed","response":{"error":null,"incomplete_details":null,"usage":{"input_tokens":21,"output_tokens":6}}}"#,
];
const ENDS: &[&str] = &[
    r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"max_output_tokens"}}}"#,
    r#"{"type":"response.incomplete","response":{"incomplete_details":{"reason":"content_filter"}}}"#,
    r#"{"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"m"}}}"#,
    r#"{"type":"response.failed","response":{"error":{"code":"server_error"}}}"#,
    r#"{"type":"error","code":"rate limit!","error":{"code":"x_y"}}"#,
    r#"{"type":"error","code":"server_error"}"#,
    r#"{"type":"error"}"#,
    "{not json}",
    "[DONE]",
];
const REFUSALS: &[&str] = &[
    r#"{"error":{"code":"subscription_sharing_usage_limit_exceeded","param":null,"message":"Limit"}}"#,
    r#"{"error":{"code":"subscription_sharing_user_not_eligible","message":"No"}}"#,
    r#"{"error":{"code":"subscription_sharing_usage_unavailable"}}"#,
    r#"{"error":{"code":"subscription_sharing_user_unavailable"}}"#,
    r#"{"error":{"code":"unsupported_value","param":"reasoning.effort"}}"#,
    r#"{"error":{"code":"unsupported_value","param":"model"}}"#,
    r#"{"error":{"code":"model_not_found","param":"model"}}"#,
    r#"{"error":{"code":17,"param":["model"]}}"#,
    r#"{"error":"access-secret"}"#,
    r#"{"detail":"access-secret"}"#,
    "",
];
const TOKENS: &[&str] = &[
    r#"{"access_token":"access-new","refresh_token":"refresh-new","id_token":"x.y.z","token_type":"Bearer","expires_in":3600,"scope":"openid chatgpt.tokens.use.direct"}"#,
    r#"{"access_token":"access-new","token_type":"bearer","earliest_refresh_at":12}"#,
    r#"{"access_token":"access-new","token_type":"bearer","id_token":"x.y.z","scope":"openid","earliest_refresh_at":"soon"}"#,
    r#"{"access_token":"access-new","token_type":"DPoP","expires_in":-1}"#,
];
const TOKEN_ERRORS: &[&str] = &[
    r#"{"error":"invalid_grant","error_description":"refresh-secret"}"#,
    r#"{"error":"refresh_token_reused"}"#,
    r#"{"error":{"code":"token_expired"}}"#,
    r#"{"error":"invalid_client"}"#,
    r#"{"error":"the token refresh-secret is wrong"}"#,
    r#"{"error":"server_error"}"#,
    "refresh-secret",
];

fn response(random: &mut Random) -> Reply {
    if random.one_in(3) {
        let reply = Reply::new(*random.pick(&[400, 400, 401, 401, 403, 404, 429, 500, 302]), (*random.pick(REFUSALS)).to_owned());
        return if random.one_in(2) { reply.header("x-request-id", random.pick(&["req_12", "no request"])) } else { reply };
    }
    let mut events: Vec<&str> = EVENTS.to_vec();
    match random.below(8) {
        0 => { let last = events.len() - 1; events[last] = random.pick(ENDS); }
        1 => { events.pop(); }
        2 => events.insert(2, random.pick(ENDS)),
        3 => events = vec![EVENTS[0], EVENTS[4]],
        _ => {}
    }
    let text: String = events.iter().map(|event| format!("data: {event}\n\n")).collect();
    let last = text.rfind("data: ").unwrap_or(0);
    let mut reply = Reply::new(200, text);
    reply.pieces = *random.pick(&[1, 2, 5]);
    reply.end = if random.one_in(12) { End::CutChunks(random.below(last.max(1))) } else { End::Chunks };
    reply
}

fn token_answer(random: &mut Random) -> Reply {
    if random.one_in(2) { Reply::new(200, (*random.pick(TOKENS)).to_owned()) } else { Reply::new(*random.pick(&[400, 400, 401, 429, 503]), (*random.pick(TOKEN_ERRORS)).to_owned()) }
}

fn work(random: &mut Random, server: &Server, lock_file: &str, texts: &[String]) -> Work {
    let answers: Vec<Reply> = (0..12).map(|_| response(random)).collect();
    let token = token_answer(random);
    let models = Reply::new(*random.pick(&[200, 200, 401, 500]), "{}");
    let base = server.script(move |asked, before| match asked.path.as_str() {
        "/v1/responses" => answers[before % answers.len()].clone(),
        "/v1/models" => models.clone(),
        _ => token.clone(),
    });
    let ago = *random.mostly(&[5], &[7_200, 3_590]);
    let scopes = *random.mostly(&[r#"["chatgpt.tokens.use.direct"]"#], &["[]"]);
    let refresh = *random.mostly(&[r#""refresh-secret""#], &["null"]);
    let session = random.mostly(&["Active"], &["SignedOut", "Ended"]);
    let session = match *session {
        "Active" => format!(r#"{{"Active":{{"id_token":"id-secret","access_token":"access-secret","refresh_token":{refresh},"scopes":{scopes},"saved_at":{},"expires_in":3600}}}}"#, now() - ago),
        "Ended" => r#"{"Ended":{"id_token":"x"}}"#.to_owned(),
        _ => r#""SignedOut""#.to_owned(),
    };
    let record = format!(r#"{{"host_id":"h","account":{{"client_id":"oaiapp_1","issuer":"i","subject":"s","email":"a@example.com","session":{session}}}}}"#);
    // Only at the start, because later it depends on whether the end of the last answer came by then.
    let mut steps = if random.one_in(4) { vec!["warm".to_owned()] } else { Vec::new() };
    steps.extend((0..*random.pick(&[2, 3, 4])).map(|_| (*random.mostly(&["rewrite"], &["check"])).to_owned()));
    Work { base, record: if random.one_in(30) { "{}".to_owned() } else { record }, lock_file: lock_file.to_owned(), model: random.mostly(&["gpt-6-luna"], &[" m ", ""]).to_string(), system: if random.one_in(4) { String::new() } else { random.pick(texts).clone() }, user: random.pick(texts).clone(), steps }
}

fn state(state: ChatGptState) -> &'static str {
    match state {
        ChatGptState::SignedOut => "out",
        ChatGptState::WaitingForBrowser => "waiting",
        ChatGptState::Connected { plan_use: true } => "in",
        ChatGptState::Connected { plan_use: false } => "no plan",
        ChatGptState::SignInAgain => "again",
    }
}

/// What a connection that broke left behind is no matter of being the same.
fn unbroken(said: String, tokens: &mut Vec<String>) -> String {
    if said.contains(BROKE) { tokens.clear(); BROKE.to_owned() } else { said }
}

fn run(work: &Work) -> Result<Value> {
    let endpoints = ChatGptEndpoints { issuer: work.base.clone(), api: format!("{}/v1", work.base) };
    let account = Arc::new(ChatGptAccount::new(Arc::new(Written), SecretRef::new(work.record.as_str()), work.lock_file.clone().into(), &endpoints)?);
    let provider = ChatGptProvider::new(ProviderId::new("chatgpt"), work.model.as_str(), Arc::clone(&account))?;
    let mut told = Vec::new();
    for step in &work.steps {
        let mut tokens: Vec<String> = Vec::new();
        let said = match step.as_str() {
            "check" => { let verdict = plain_verdict(&provider.test_connection(Duration::from_secs(5))).to_string(); if verdict.contains(BROKE) { BROKE.to_owned() } else { verdict } }
            "warm" => provider.warm(Instant::now() + Duration::from_secs(5)).map_or_else(|why| plain(&why.to_string()), |()| "warm".to_owned()),
            _ => {
                let request = LlmRequest { system_prompt: work.system.clone(), user_prompt: work.user.clone(), max_tokens: 64, temperature: 0.2, deadline: Instant::now() + Duration::from_secs(5) };
                match provider.complete(&request, &mut |token| tokens.push(token.to_owned())) {
                    Ok(it) => format!("{} {:?} {:?}", it.text, it.prompt_tokens, it.completion_tokens).replace("Some(", "").replace(')', ""),
                    Err(why) => plain(&why.to_string()),
                }
            }
        };
        let said = unbroken(said, &mut tokens);
        let status = account.status()?;
        told.push(json!({"said": said, "tokens": tokens, "state": state(status.state), "email": status.email, "limit": status.limit_reached, "knows": status.knows_account}));
    }
    Ok(json!(told))
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let words: Vec<String> = ["llm.chatgpt", "llm.openai"].iter().flat_map(|name| literals(name)).collect();
    let texts = with_changed_copies(words.clone(), 2_000, &mut random);
    let owned = |files: &[&str]| files.iter().map(ToString::to_string).collect::<Vec<_>>();

    module.saved::<Record>("record", &owned(RECORDS), 20_000);
    let ages: Vec<Age> = (0..5_000).map(|_| Age {
        ago: *random.pick(&[-100, 5, 100, 3_000, 3_100, 3_500, 3_600, 90_000]),
        expires_in: *random.pick(&[0, 60, 3_600, 3_650, 86_400, u64::MAX]),
        refresh: !random.one_in(5),
        earliest_in: *random.pick(&[None, Some(-50), Some(50)]),
    }).collect();
    module.case("age", ages, |age| {
        let tokens = Tokens { id_token: String::new(), access_token: String::new(), refresh_token: age.refresh.then(String::new), scopes: Vec::new(), saved_at: at(-age.ago), expires_in: age.expires_in, earliest_refresh_at: age.earliest_in.map(at) };
        json!([tokens.is_usable(), tokens.is_due()])
    });

    let signers = [signer("2048"), signer("2048"), signer("3072")];
    let good = [
        r#"{"iss":"https://auth.openai.com","aud":"oaiapp_1","sub":"user-1","exp":1767000002,"iat":1767000001,"nonce":"n-1","email":"a@example.com"}"#,
        r#"{"iss":"https://auth.openai.com","aud":["oaiapp_1"],"sub":"user-1","exp":1767000002,"iat":1767000006,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":["b","oaiapp_1"],"azp":"oaiapp_1","sub":"user-1","exp":1767000005,"iat":1767000001,"nonce":"n-1","more":[1]}"#,
        r#"{"iss":"https://auth.openai.com","aud":["b","oaiapp_1"],"azp":"b","sub":"user-1","exp":1767000002,"iat":1767000001,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":[],"sub":"","exp":1767000003,"iat":1767000001,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":"oaiapp_1","sub":"","exp":1767000003,"iat":1767000001,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":"oaiapp_1","sub":"","exp":18446744073709551615,"iat":1767000001,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":"oaiapp_1","sub":"s","exp":1767000002,"iat":1767000004,"nonce":"n-1"}"#,
        r#"{"iss":"https://auth.openai.com","aud":"oaiapp_1","sub":"s","exp":1767000002,"iat":1767000001,"nonce":null}"#,
    ];
    let claims = changed_json(&owned(&good), &words, 1_500, &mut random);
    let headers = changed_json(&owned(&[r#"{"alg":"RS256","kid":"key-1","typ":"JWT"}"#, r#"{"alg":"none","kid":"key-1"}"#, r#"{"alg":"RS256","kid":""}"#, r#"{"alg":"RS256","kid":"key-2"}"#]), &words, 200, &mut random);
    let sets = changed_json(&owned(&[
        r#"{"keys":[{"kty":"RSA","kid":"key-1","alg":"RS256","use":"sig","n":"{n}","e":"AQAB"},{"kty":"EC","kid":"key-1","crv":"P-256"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{n}","e":"AQAB"},{"kty":"RSA","kid":"key-2","n":"{other}","e":"AQAB"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{other}","e":"AQAB"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{n}","e":"AAEAAQ"},{"kty":"RSA","kid":"key-1","use":"enc","n":"{n}","e":"AQAB"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{n}","e":"Aw"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{n}","e":"AA"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"AAAA","e":"AQAB"}]}"#,
        r#"{"keys":[{"kty":"RSA","kid":"key-1","n":"{n}","e":"AQAB"},{"kty":"RSA","kid":"key-1","n":"{n}","e":"AQAB"}]}"#,
    ]), &words, 300, &mut random);
    let checks: Vec<Check> = (0..3_000).map(|_| check(&mut random, &signers, &claims, &headers, &sets)).collect();
    let validated = |it: &Check| -> Value {
        let Ok(keys) = serde_json::from_str::<KeySet>(&it.keys) else { return json!("no keys") };
        match validate(&it.token, &keys, &Expected { issuer: &it.issuer, client_id: &it.client_id, nonce: &it.nonce }) {
            Ok(identity) => json!([identity.issuer, identity.subject, identity.email]),
            Err(why) => json!(why),
        }
    };
    let good = checks.iter().filter(|it| validated(it).is_array()).count();
    assert!((700..2_500).contains(&good), "{good} tokens are good");
    module.case("id_token", checks, validated);

    let targets: Vec<String> = (0..10_000).map(|_| {
        let path = random.mostly(&["/auth/callback"], &["/", "/auth/callback/", "auth/callback", "//x/auth/callback", "/a/../auth/callback", "http://other/auth/callback", "/auth/Callback", "/auth/%63allback", "*", "\\auth\\callback"]).to_string();
        let mut target = path;
        for i in 0..random.below(5) {
            target += if i == 0 { "?" } else { random.mostly(&["&"], &["&&", ";", "?", "#"]) };
            target += random.pick(&["state=a", "code=b+c%20d", "state", "=x", "c%6Fde=%zz%ff", "code=", "x=y=z", "error=é", "client_id=oaiapp_1"]);
        }
        target
    }).collect();
    module.case("params", targets, |target| open_llm::chatgpt::callback::inside::params(target).map(|all| all.into_iter().collect::<BTreeMap<_, _>>()));

    let accounts: Vec<Option<Account>> = RECORDS.iter().map(|text| serde_json::from_str::<Record>(text).unwrap().account).collect();
    let pages: Vec<Page> = (0..5_000).map(|_| Page { client_id: random.pick(&["dynamic_agent_client", "oaiapp_1", "a b&c"]).to_string(), text: random.pick(&texts).clone(), state: random.pick(&texts).clone(), account: random.pick(&accounts).clone(), ask_again: random.one_in(2) }).collect();
    let oauth = OAuth::new("https://auth.openai.com").ok().unwrap();
    module.case("page", pages, |it| {
        let attempt = Attempt { client_id: it.client_id.clone(), redirect_uri: "http://127.0.0.1:5000/auth/callback".to_owned(), state: it.state.clone(), nonce: it.text.clone(), verifier: it.text.clone() };
        oauth.authorize_url(&attempt, &it.text, it.account.as_ref(), it.ask_again).unwrap()
    });
    module.case("as_code", texts.clone(), |text| as_code(text));
    let mut bodies = changed_json(&owned(TOKEN_ERRORS).into_iter().filter(|text| text.starts_with('{')).collect::<Vec<_>>(), &words, 5_000, &mut random);
    bodies.extend(texts.iter().cloned());
    module.case("error_code", bodies, |body| error_code(body));
    let shown: Vec<Shown> = (0..3_000).map(|_| Shown { who: "OpenAI".to_owned(), status: *random.pick(&[200, 404]), code: random.one_in(2).then(|| random.pick(&texts).clone()), request: random.one_in(2).then(|| random.pick(&words).clone()) }).collect();
    module.case("describe", shown, |it| describe(&it.who, it.status, it.code.as_deref(), it.request.as_deref()));

    let server = Server::start();
    let answers = changed_json(&owned(TOKENS), &words, 1_000, &mut random);
    let before = |record: &str| serde_json::from_str::<Record>(record).unwrap().tokens().cloned().unwrap();
    let trips: Vec<Trip> = (0..700).map(|i| {
        let what = if i < 24 { "revoke" } else { *random.pick(&["exchange", "refresh", "keys"]) };
        let mut reply = if random.one_in(3) { token_answer(&mut random) } else { Reply::new(200, random.pick(&answers).clone()) };
        if what == "keys" { reply = Reply::new(*random.mostly(&[200], &[404]), random.pick(&sets).clone()); }
        if random.one_in(20) { reply.body = vec![b' '; random.pick(&[64 * 1024, 256 * 1024]) + random.below(2)]; reply.body[0] = b'{'; reply.body[1] = b'}'; }
        let discovery = Reply::new(*random.mostly(&[200], &[500]), random.mostly(&["{base}{\"revocation_endpoint\":\"{base}/revoke/\"}"], &["{\"revocation_endpoint\":\"http://example.com\"}", "{}"]).to_string());
        let ended = Reply::new(*random.pick(&[200, 200, 400, 503]), "{}");
        let base = server.script(move |asked, _| match asked.path.as_str() {
            "/.well-known/openid-configuration" => discovery.clone(),
            "/revoke" => ended.clone(),
            _ => reply.clone(),
        });
        let mut tokens = before(RECORDS[0]);
        if random.one_in(5) { tokens.refresh_token = None }
        // A form may leave these as they are, and Rust does.
        let text = random.pick(&texts).replace(['(', ')', '~', '!', '\''], "");
        Trip { base, what: what.to_owned(), text, before: tokens }
    }).collect();
    module.case("trip", trips, |it| {
        let oauth = OAuth::new(&it.base).ok().unwrap();
        let attempt = Attempt { client_id: it.text.clone(), redirect_uri: "http://127.0.0.1:5000/auth/callback".to_owned(), state: String::new(), nonce: String::new(), verifier: it.text.clone() };
        let value = match it.what.as_str() {
            "exchange" => timeless(oauth.exchange(&attempt, "oaiapp_1", &it.text)),
            "refresh" => timeless(oauth.refresh("oaiapp_1", &it.before)),
            "keys" => oauth.keys().map_or_else(|why| wrong(&TokenError::Other(why)), |_| json!("keys")),
            _ => json!(oauth.revoke("oaiapp_1", &it.text)),
        };
        json!({"value": value, "seen": server.seen(&it.base)})
    });

    let lock_file = std::env::temp_dir().join(format!("onset-compare-chatgpt-{}", std::process::id()));
    let some: Vec<Work> = (0..1_200).map(|_| work(&mut random, &server, lock_file.to_str().unwrap(), &texts)).collect();
    module.case("requests", some, |work| {
        let told = run(work).unwrap_or_else(|why| json!(plain(&why.to_string())));
        json!({"told": told, "seen": server.seen(&work.base)})
    });
    let _ = std::fs::remove_file(lock_file);
}
