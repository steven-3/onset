#![allow(dead_code)]

use inflect_core::{LlmRequest, Result, SecretRef, SecretStore};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub target: String,
    pub headers: HashMap<String, String>,
    pub body: String,
}

#[derive(Clone)]
pub enum MockAction {
    Response {
        status: u16,
        content_type: String,
        body: String,
        extra_headers: Vec<(String, String)>,
    },
    Stream {
        status: u16,
        content_type: String,
        chunks: Vec<(Duration, String)>,
    },
    StallBeforeHeaders {
        delay: Duration,
    },
}

pub struct MockServer {
    base_url: String,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    pub fn start(actions: Vec<MockAction>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        listener
            .set_nonblocking(true)
            .expect("set_nonblocking on listener");
        let addr = listener.local_addr().expect("local_addr");
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let reqs_bg = Arc::clone(&requests);
        let stop_bg = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            let mut action_iter = actions.into_iter();
            let mut workers = Vec::new();
            while !stop_bg.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let Some(action) = action_iter.next() else {
                            break;
                        };
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                        let reqs_conn = Arc::clone(&reqs_bg);
                        let stop_conn = Arc::clone(&stop_bg);
                        workers.push(thread::spawn(move || {
                            handle_connection(stream, action, &reqs_conn, &stop_conn);
                        }));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
            for worker in workers {
                let _ = worker.join();
            }
        });

        Self {
            base_url: format!("http://{addr}"),
            requests,
            stop,
            handle: Some(handle),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("lock requests").clone()
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn handle_connection(
    mut stream: TcpStream,
    action: MockAction,
    requests: &Mutex<Vec<RecordedRequest>>,
    stop: &AtomicBool,
) {
    let Some(recorded) = read_http_request(&stream) else {
        return;
    };
    requests.lock().expect("lock requests").push(recorded);

    match action {
        MockAction::Response {
            status,
            content_type,
            body,
            extra_headers,
        } => {
            let mut header = format!(
                "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n",
                reason_phrase(status),
                body.len()
            );
            for (k, v) in extra_headers {
                header.push_str(&format!("{k}: {v}\r\n"));
            }
            header.push_str("\r\n");
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(body.as_bytes());
            let _ = stream.flush();
        }
        MockAction::Stream {
            status,
            content_type,
            chunks,
        } => {
            let header = format!(
                "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                reason_phrase(status),
            );
            if stream.write_all(header.as_bytes()).is_err() {
                return;
            }
            let _ = stream.flush();
            for (delay, chunk) in chunks {
                if !sleep_interruptible(delay, stop) {
                    return;
                }
                let frame = format!("{:x}\r\n{}\r\n", chunk.len(), chunk);
                if stream.write_all(frame.as_bytes()).is_err() {
                    return;
                }
                if stream.flush().is_err() {
                    return;
                }
            }
            let _ = stream.write_all(b"0\r\n\r\n");
            let _ = stream.flush();
        }
        MockAction::StallBeforeHeaders { delay } => {
            let _ = sleep_interruptible(delay, stop);
        }
    }
}

fn sleep_interruptible(delay: Duration, stop: &AtomicBool) -> bool {
    let until = Instant::now() + delay;
    while Instant::now() < until {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        let step = until
            .saturating_duration_since(Instant::now())
            .min(Duration::from_millis(10));
        thread::sleep(step);
    }
    !stop.load(Ordering::Relaxed)
}

fn read_http_request(stream: &TcpStream) -> Option<RecordedRequest> {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();

    let mut headers = HashMap::new();
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_owned();
            if key == "content-length" {
                content_length = val.parse().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }

    let mut body_bytes = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body_bytes).ok()?;
    }
    let body = String::from_utf8_lossy(&body_bytes).into_owned();

    Some(RecordedRequest {
        method,
        target,
        headers,
        body,
    })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

pub fn sample_request(timeout: Duration) -> LlmRequest {
    LlmRequest {
        system_prompt: "Clean up spoken filler words.".to_owned(),
        user_prompt: "um so like I think we should ship it".to_owned(),
        max_tokens: 128,
        temperature: 0.0,
        deadline: Instant::now() + timeout,
    }
}

#[derive(Default)]
pub struct MemorySecrets {
    map: Mutex<HashMap<String, String>>,
}

impl MemorySecrets {
    pub fn with(entries: &[(&str, &str)]) -> Self {
        let mut map = HashMap::new();
        for (k, v) in entries {
            map.insert((*k).to_owned(), (*v).to_owned());
        }
        Self {
            map: Mutex::new(map),
        }
    }
}

impl SecretStore for MemorySecrets {
    fn get(&self, key: &SecretRef) -> Result<Option<String>> {
        Ok(self
            .map
            .lock()
            .expect("lock secrets")
            .get(key.as_str())
            .cloned())
    }

    fn set(&self, key: &SecretRef, secret: &str) -> Result<()> {
        self.map
            .lock()
            .expect("lock secrets")
            .insert(key.as_str().to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, key: &SecretRef) -> Result<()> {
        self.map.lock().expect("lock secrets").remove(key.as_str());
        Ok(())
    }
}
