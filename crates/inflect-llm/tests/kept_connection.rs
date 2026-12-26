//! What a service gets when it keeps its connections open: one connection for many dictations.
mod common;

use common::sample_request;
use inflect_core::{LlmProvider, ProviderId};
use inflect_llm::{AnthropicProvider, GeminiProvider, OpenAiCompatibleProvider};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::thread;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(20);
const OPENAI: &str =
    "data: {\"choices\":[{\"delta\":{\"content\":\"Ship it.\"}}]}\n\ndata: [DONE]\n\n";
const ANTHROPIC: &str = "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Ship it.\"}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
const GEMINI: &str =
    "data: {\"candidates\":[{\"content\":{\"parts\":[{\"text\":\"Ship it.\"}]}}]}\n\n";

/// Runs `serve` on every connection, with its number, and returns the address.
fn service(serve: impl Fn(usize, TcpStream) + Clone + Send + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://{}", listener.local_addr().expect("address"));
    thread::spawn(move || {
        for (connection, stream) in listener.incoming().flatten().enumerate() {
            let serve = serve.clone();
            thread::spawn(move || serve(connection, stream));
        }
    });
    url
}

/// Reads one request to its end. False when the client closed the connection.
fn read_request(stream: &TcpStream) -> bool {
    let mut reader = BufReader::new(stream);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return false;
        }
        if line == "\r\n" {
            return reader.read_exact(&mut vec![0; length]).is_ok();
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().expect("length");
        }
    }
}

fn send_events(mut stream: &TcpStream, events: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n{:x}\r\n{events}\r\n",
        events.len()
    );
}

fn send_end(mut stream: &TcpStream) {
    let _ = stream.write_all(b"0\r\n\r\n");
}

fn openai(url: &str) -> Box<dyn LlmProvider> {
    Box::new(OpenAiCompatibleProvider::new(ProviderId::new("p"), url, "m", None).expect("openai"))
}

fn anthropic(url: &str) -> Box<dyn LlmProvider> {
    Box::new(
        AnthropicProvider::with_base_url(ProviderId::new("p"), url, "m", "k").expect("anthropic"),
    )
}

fn gemini(url: &str) -> Box<dyn LlmProvider> {
    Box::new(GeminiProvider::with_base_url(ProviderId::new("p"), url, "m", "k").expect("gemini"))
}

#[test]
fn a_stream_that_ends_after_its_last_event_keeps_the_connection() {
    type Make = fn(&str) -> Box<dyn LlmProvider>;
    for (make, events) in [(openai as Make, OPENAI), (anthropic, ANTHROPIC)] {
        let (tx, connections) = channel();
        let url = service(move |connection, stream| {
            while read_request(&stream) {
                let _ = tx.send(connection);
                send_events(&stream, events);
                thread::sleep(Duration::from_millis(50));
                send_end(&stream);
            }
        });
        let provider = make(&url);
        // The rest of a stream is read on another thread, so on a busy computer a few answers
        // may pass before one of their connections is back.
        let kept = (0..20).any(|asked| {
            let answer = provider.complete(&sample_request(PATIENCE), &mut |_| {});
            assert_eq!(answer.expect("answer").text, "Ship it.");
            thread::sleep(Duration::from_millis(100));
            connections.recv().expect("a request") < asked
        });
        assert!(kept, "every request opened a connection");
    }
}

#[test]
fn the_text_does_not_wait_for_the_end_of_the_stream() {
    let (returned, wait) = channel::<()>();
    let wait = std::sync::Arc::new(std::sync::Mutex::new(wait));
    let url = service(move |_, stream| {
        if read_request(&stream) {
            send_events(&stream, OPENAI);
            let _ = wait.lock().expect("lock").recv_timeout(PATIENCE);
            send_end(&stream);
        }
    });
    let started = Instant::now();
    let answer = openai(&url).complete(&sample_request(PATIENCE), &mut |_| {});
    assert_eq!(answer.expect("answer").text, "Ship it.");
    assert!(started.elapsed() < PATIENCE / 2);
    returned.send(()).expect("the service still holds the end");
}

/// Answers the first request, and closes every connection on a later one that `fails` names by
/// its connection. Tells each request it got.
fn closing_service(events: &'static str, fails: fn(usize) -> bool) -> (String, Receiver<usize>) {
    let (tx, requests) = channel();
    let url = service(move |connection, stream| {
        let mut answered = false;
        while read_request(&stream) {
            let _ = tx.send(connection);
            if (answered || connection > 0) && fails(connection) {
                return;
            }
            send_events(&stream, events);
            send_end(&stream);
            answered = true;
        }
    });
    (url, requests)
}

#[test]
fn a_request_on_a_connection_the_service_just_closed_is_sent_again() {
    type Make = fn(&str) -> Box<dyn LlmProvider>;
    for (make, events) in [
        (openai as Make, OPENAI),
        (anthropic, ANTHROPIC),
        (gemini, GEMINI),
    ] {
        let (url, requests) = closing_service(events, |connection| connection == 0);
        let provider = make(&url);
        for _ in 0..2 {
            let answer = provider.complete(&sample_request(PATIENCE), &mut |_| {});
            assert_eq!(answer.expect("answer").text, "Ship it.");
        }
        assert_eq!(requests.try_iter().last(), Some(1), "on a new connection");
    }
}

#[test]
fn a_service_that_closes_every_connection_is_asked_twice_at_most() {
    let (url, requests) = closing_service(OPENAI, |_| true);
    let provider = openai(&url);
    let ask = || provider.complete(&sample_request(PATIENCE), &mut |_| {});
    ask().expect("the first answer");
    assert_eq!(requests.try_iter().count(), 1);
    ask().expect_err("no answer");
    assert_eq!(requests.try_iter().count(), 2);
}
