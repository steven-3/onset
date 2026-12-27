//! The page on this computer that the browser comes back to after a sign-in.

use inflect_core::copy;
use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use url::Url;

pub(super) const PATH: &str = "/auth/callback";
const LOOK_AGAIN: Duration = Duration::from_millis(50);
/// A browser opens connections it may never use.
const REQUEST_LIMIT: Duration = Duration::from_secs(1);
const REQUEST_BYTES: usize = 16 * 1024;

/// The browser came back, and waits for its page.
pub(super) struct Callback {
    params: HashMap<String, String>,
    browser: TcpStream,
}

pub(super) enum Waited {
    Came(Callback),
    Cancelled,
    TimedOut,
}

/// Waits for the browser to bring `state` back. Any other request gets a page that says so, and the
/// wait goes on: anything on this computer can ask for this address.
pub(super) fn wait(
    listener: &TcpListener,
    state: &str,
    cancelled: &AtomicBool,
    limit: Duration,
) -> Waited {
    let deadline = Instant::now() + limit;
    loop {
        if cancelled.load(Ordering::SeqCst) {
            return Waited::Cancelled;
        }
        if Instant::now() >= deadline {
            return Waited::TimedOut;
        }
        let mut browser = match listener.accept() {
            Ok((browser, _)) => browser,
            Err(_) => {
                thread::sleep(LOOK_AGAIN);
                continue;
            }
        };
        let Some(target) = read_target(&mut browser) else {
            continue;
        };
        let Some(params) = params_of(&target) else {
            answer(&mut browser, "404 Not Found", "");
            continue;
        };
        if params.get("state").map(String::as_str) != Some(state) {
            answer(&mut browser, "400 Bad Request", copy::CHATGPT_PAGE_OLD);
            continue;
        }
        return Waited::Came(Callback { params, browser });
    }
}

impl Callback {
    pub fn param(&self, name: &str) -> Option<&str> {
        self.params
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    pub fn finish(mut self, signed_in: bool) {
        let words = if signed_in {
            copy::CHATGPT_PAGE_DONE
        } else {
            copy::CHATGPT_PAGE_FAILED
        };
        answer(&mut self.browser, "200 OK", words);
    }
}

/// The address in the first line of a GET, once its headers have all come.
fn read_target(browser: &mut TcpStream) -> Option<String> {
    browser.set_nonblocking(false).ok()?;
    browser.set_write_timeout(Some(REQUEST_LIMIT)).ok()?;
    let deadline = Instant::now() + REQUEST_LIMIT;
    let mut request = Vec::new();
    let mut part = [0u8; 2048];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() || request.len() > REQUEST_BYTES {
            return None;
        }
        browser.set_read_timeout(Some(left)).ok()?;
        match browser.read(&mut part) {
            Ok(0) => return None,
            Ok(read) => request.extend_from_slice(&part[..read]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let request = String::from_utf8(request).ok()?;
    let mut words = request.lines().next()?.split(' ');
    (words.next() == Some("GET")).then_some(())?;
    words.next().map(ToOwned::to_owned)
}

/// `None` for another page. A name given twice is not taken: which one counts would be a guess.
fn params_of(target: &str) -> Option<HashMap<String, String>> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != PATH {
        return None;
    }
    let mut params = HashMap::new();
    for (name, value) in url.query_pairs() {
        if params
            .insert(name.into_owned(), value.into_owned())
            .is_some()
        {
            return Some(HashMap::new());
        }
    }
    Some(params)
}

fn answer(browser: &mut TcpStream, status: &str, words: &str) {
    let page = format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Onset</title>\
         <meta name=\"color-scheme\" content=\"light dark\">\
         <body style=\"font:16px system-ui;margin:20vh auto;max-width:26em;padding:0 1em\">\
         <p>{words}</p></body></html>"
    );
    let _ = write!(
        browser,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    let _ = browser.flush();
}
