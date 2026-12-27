//! A made-up OpenAI on this computer: its authorization server, its keys and the Responses API.
//! Keeps connections open, as the real one does.

#![allow(dead_code)]

use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::{KeyPair, KeySize};
use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
use inflect_llm::ChatGptEndpoints;
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const ALL_SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub headers: HashMap<String, String>,
    pub body: String,
    /// Which connection it came over.
    pub connection: usize,
}

impl Request {
    pub fn form(&self) -> HashMap<String, String> {
        form(&self.body)
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).expect("JSON body")
    }

    pub fn bearer(&self) -> &str {
        self.headers["authorization"]
            .strip_prefix("Bearer ")
            .expect("bearer")
    }
}

#[derive(Clone)]
pub enum Reply {
    Json(u16, Value),
    /// Pieces of a stream, each after a wait. `whole` ends it as HTTP wants.
    Stream {
        pieces: Vec<(Duration, String)>,
        whole: bool,
    },
}

#[derive(Default)]
struct Script {
    requests: Vec<Request>,
    replies: HashMap<String, VecDeque<Reply>>,
    connections: usize,
    /// Of the sign-in under way, as the browser saw them.
    nonce: String,
    client: String,
    /// Changes made to the claims of the next ID token.
    claims: Value,
    scopes: String,
    token_number: usize,
    token_delay: Duration,
}

pub struct OpenAi {
    pub base: String,
    script: Arc<Mutex<Script>>,
}

fn signing_key() -> &'static KeyPair {
    static KEY: OnceLock<KeyPair> = OnceLock::new();
    KEY.get_or_init(|| KeyPair::generate(KeySize::Rsa2048).expect("RSA key"))
}

impl OpenAi {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let script = Arc::new(Mutex::new(Script {
            scopes: ALL_SCOPES.to_owned(),
            claims: json!({}),
            ..Script::default()
        }));
        let (served, address) = (Arc::clone(&script), base.clone());
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (script, base) = (Arc::clone(&served), address.clone());
                let connection = {
                    let mut script = script.lock().expect("script");
                    script.connections += 1;
                    script.connections
                };
                thread::spawn(move || serve(stream, connection, &base, &script));
            }
        });
        Self { base, script }
    }

    pub fn endpoints(&self) -> ChatGptEndpoints {
        ChatGptEndpoints {
            issuer: self.base.clone(),
            api: format!("{}/v1", self.base),
        }
    }

    /// The next answers at `path`, in place of the usual one.
    pub fn answer(&self, path: &str, replies: impl IntoIterator<Item = Reply>) {
        self.script
            .lock()
            .expect("script")
            .replies
            .entry(path.to_owned())
            .or_default()
            .extend(replies);
    }

    pub fn grant(&self, scopes: &str) {
        self.script.lock().expect("script").scopes = scopes.to_owned();
    }

    pub fn change_claims(&self, claims: Value) {
        self.script.lock().expect("script").claims = claims;
    }

    pub fn slow_tokens(&self, delay: Duration) {
        self.script.lock().expect("script").token_delay = delay;
    }

    pub fn requests(&self, path: &str) -> Vec<Request> {
        let script = self.script.lock().expect("script");
        script
            .requests
            .iter()
            .filter(|request| request.path == path)
            .cloned()
            .collect()
    }

    /// What the browser does once the user agreed: it goes back to Onset. Returns the page there.
    pub fn agree(&self, page: &str) -> String {
        let asked = query(page);
        let client = match asked["client_id"].as_str() {
            "dynamic_agent_client" => "oaiapp_issued",
            issued => issued,
        };
        {
            let mut script = self.script.lock().expect("script");
            script.nonce.clone_from(&asked["nonce"]);
            client.clone_into(&mut script.client);
        }
        browse(&format!(
            "{}?code=the-code&state={}&client_id={client}",
            asked["redirect_uri"], asked["state"]
        ))
    }
}

pub fn deltas(text: &[&str]) -> String {
    let mut stream = String::from(
        "event: response.created\ndata: {\"type\":\"response.created\",\"response\":{\"error\":null}}\n\n",
    );
    for piece in text {
        let event = json!({"type": "response.output_text.delta", "delta": piece});
        let _ = write!(
            stream,
            "event: response.output_text.delta\ndata: {event}\n\n"
        );
    }
    stream
}

pub fn completed(text: &[&str]) -> Reply {
    let end = json!({"type": "response.completed", "response": {
        "error": null, "incomplete_details": null,
        "usage": {"input_tokens": 21, "output_tokens": 6}}});
    stream(format!("{}data: {end}\n\n", deltas(text)))
}

pub fn stream(events: String) -> Reply {
    Reply::Stream {
        pieces: vec![(Duration::ZERO, events)],
        whole: true,
    }
}

pub fn api_error(status: u16, code: &str, param: Option<&str>, message: &str) -> Reply {
    Reply::Json(
        status,
        json!({"error": {"code": code, "param": param, "message": message}}),
    )
}

pub fn query(address: &str) -> HashMap<String, String> {
    form(address.split_once('?').map_or("", |(_, query)| query))
}

fn form(text: &str) -> HashMap<String, String> {
    text.split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (unescape(name), unescape(value)))
        .collect()
}

fn unescape(text: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        match byte {
            b'+' => bytes.push(b' '),
            b'%' => {
                let hex = [rest.next().expect("hex"), rest.next().expect("hex")];
                let hex = std::str::from_utf8(&hex).expect("hex");
                bytes.push(u8::from_str_radix(hex, 16).expect("hex"));
            }
            other => bytes.push(other),
        }
    }
    String::from_utf8(bytes).expect("UTF-8")
}

/// Opens an address as a browser does. Returns the status line and the page.
pub fn browse(address: &str) -> String {
    let rest = address.strip_prefix("http://").expect("http");
    let (host, path) = rest.split_once('/').expect("path");
    let mut stream = TcpStream::connect(host).expect("connect");
    write!(
        stream,
        "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .expect("ask");
    let mut page = String::new();
    let _ = stream.read_to_string(&mut page);
    page
}

fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let bits = three
            .iter()
            .fold(0u32, |bits, byte| (bits << 8) | u32::from(*byte))
            << (8 * (3 - three.len()));
        for place in 0..=three.len() {
            text.push(char::from(
                SIGNS[(bits >> (18 - 6 * place)) as usize & 0x3f],
            ));
        }
    }
    text
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs()
}

fn id_token(issuer: &str, script: &Script) -> String {
    let mut claims = json!({
        "iss": issuer, "aud": script.client, "sub": "user-1", "email": "person@example.com",
        "iat": now(), "exp": now() + 3600, "nonce": script.nonce,
    });
    let changes = script.claims.as_object().expect("claims");
    for (name, value) in changes.iter().filter(|(name, _)| *name != "signature") {
        claims[name] = value.clone();
    }
    let signed = format!(
        "{}.{}",
        base64(br#"{"alg":"RS256","kid":"key-1"}"#),
        base64(claims.to_string().as_bytes())
    );
    let key = signing_key();
    let mut signature = vec![0; key.public_modulus_len()];
    let words = if changes.contains_key("signature") {
        "something else"
    } else {
        signed.as_str()
    };
    key.sign(
        &RSA_PKCS1_SHA256,
        &SystemRandom::new(),
        words.as_bytes(),
        &mut signature,
    )
    .expect("sign");
    format!("{signed}.{}", base64(&signature))
}

fn usual(path: &str, base: &str, script: &mut Script) -> Reply {
    match path {
        "/.well-known/openid-configuration" => Reply::Json(
            200,
            json!({"revocation_endpoint": format!("{base}/revoke")}),
        ),
        "/.well-known/jwks.json" => {
            let key = signing_key().public_key();
            Reply::Json(
                200,
                json!({"keys": [{"kty": "RSA", "kid": "key-1", "alg": "RS256", "use": "sig",
                    "n": base64(key.modulus().big_endian_without_leading_zero()),
                    "e": base64(key.exponent().big_endian_without_leading_zero())}]}),
            )
        }
        "/api/accounts/oauth/token" => {
            script.token_number += 1;
            let number = script.token_number;
            Reply::Json(
                200,
                json!({"access_token": format!("access-secret-{number}"),
                    "refresh_token": format!("refresh-secret-{number}"),
                    "id_token": id_token(base, script), "token_type": "Bearer",
                    "expires_in": 3600, "scope": script.scopes}),
            )
        }
        "/revoke" => Reply::Json(200, json!({})),
        "/v1/models" => Reply::Json(200, json!({"models": []})),
        "/v1/responses" => completed(&["Ship ", "it."]),
        _ => Reply::Json(404, json!({"detail": "Not Found"})),
    }
}

fn serve(stream: TcpStream, connection: usize, base: &str, script: &Mutex<Script>) {
    let mut writer = stream.try_clone().expect("clone");
    let mut reader = BufReader::new(stream);
    while let Some(request) = read_request(&mut reader, connection) {
        let path = request.path.clone();
        let (reply, delay) = {
            let mut script = script.lock().expect("script");
            script.requests.push(request);
            let planned = script.replies.get_mut(&path).and_then(VecDeque::pop_front);
            let reply = planned.unwrap_or_else(|| usual(&path, base, &mut script));
            let is_token = path == "/api/accounts/oauth/token";
            (
                reply,
                if is_token {
                    script.token_delay
                } else {
                    Duration::ZERO
                },
            )
        };
        thread::sleep(delay);
        if !send(&mut writer, reply) {
            return;
        }
    }
}

/// Whether the connection goes on.
fn send(writer: &mut TcpStream, reply: Reply) -> bool {
    match reply {
        Reply::Json(status, body) => {
            let body = body.to_string();
            write!(
                writer,
                "HTTP/1.1 {status} Status\r\nContent-Type: application/json\r\n\
                 x-request-id: req_123\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .is_ok()
        }
        Reply::Stream { pieces, whole } => {
            let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\
                 Transfer-Encoding: chunked\r\n\r\n";
            if writer.write_all(head.as_bytes()).is_err() {
                return false;
            }
            for (wait, piece) in pieces {
                thread::sleep(wait);
                if write!(writer, "{:x}\r\n{piece}\r\n", piece.len()).is_err() {
                    return false;
                }
            }
            whole && writer.write_all(b"0\r\n\r\n").is_ok()
        }
    }
}

fn read_request(reader: &mut BufReader<TcpStream>, connection: usize) -> Option<Request> {
    let mut line = String::new();
    if reader.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut words = line.split_whitespace();
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).ok()?;
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let length = headers
        .get("content-length")
        .and_then(|length| length.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
        body: String::from_utf8(body).ok()?,
        connection,
    })
}
