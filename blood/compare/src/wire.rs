//! A server on this Mac that answers what a case tells it to, for modules that go over the network.
//! Both sides ask it the same, and `seen` says what it was asked.

use crate::texts::Random;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A request as it came, with the headers that Onset sets itself.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// Those the two HTTP libraries set each in their own way.
const OTHERS: &[&str] = &["host", "connection", "content-length", "accept-encoding", "accept-language", "transfer-encoding"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Says its length, and sends all.
    Whole,
    /// Says its length, and closes after so many bytes.
    Cut(usize),
    /// In chunks, without a length.
    Chunks,
    /// In chunks, and closes after so many bytes, in the middle of one. The Mac says nothing about
    /// that: to Blood it is a whole answer that ends there.
    CutChunks(usize),
    /// Without a length: the end of the connection ends it.
    Open,
}

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub end: End,
    /// The body goes out in so many pieces, with a pause before each.
    pub pieces: usize,
    pub pause: Duration,
}

impl Reply {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self { status, headers: Vec::new(), body: body.into(), end: End::Whole, pieces: 1, pause: Duration::ZERO }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sent another way, mostly the plain one.
    pub fn sent(mut self, random: &mut Random) -> Self {
        self.pieces = *random.pick(&[1, 1, 2, 5]);
        self.end = match random.below(14) {
            0 | 1 => End::Cut(random.below(self.body.len() + 1)),
            2..5 => End::Chunks,
            5 => End::Open,
            _ => End::Whole,
        };
        self
    }
}

type Script = Box<dyn Fn(&Seen, usize) -> Reply + Send + Sync>;

struct Desk {
    script: Script,
    seen: Vec<Seen>,
}

type Desks = Arc<Mutex<HashMap<String, Arc<Mutex<Desk>>>>>;

pub struct Server {
    base: String,
    desks: Desks,
}

impl Server {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let desks = Desks::default();
        let all = desks.clone();
        std::thread::spawn(move || {
            for peer in listener.incoming().flatten() {
                let all = all.clone();
                std::thread::spawn(move || answer(peer, &all));
            }
        });
        Self { base, desks }
    }

    /// An address of its own, below which `script` answers. It gets the request, with the path below
    /// that address, and how many came before. In a header of the reply, `{here}` stands for that
    /// address without the server, and a body that starts with `{base}` gets all of it there.
    pub fn script(&self, script: impl Fn(&Seen, usize) -> Reply + Send + Sync + 'static) -> String {
        let mut desks = self.desks.lock().unwrap();
        let id = format!("w{}", desks.len());
        let base = format!("{}/{id}", self.base);
        desks.insert(id, Arc::new(Mutex::new(Desk { script: Box::new(script), seen: Vec::new() })));
        base
    }

    /// What was asked below `base` since the last time. The Blood side gets it from `<base>/seen`.
    pub fn seen(&self, base: &str) -> Vec<Seen> {
        let id = base.rsplit('/').next().unwrap();
        let desk = self.desks.lock().unwrap()[id].clone();
        let mut desk = desk.lock().unwrap();
        std::mem::take(&mut desk.seen)
    }
}

fn read(peer: &TcpStream) -> Option<Seen> {
    let mut reader = BufReader::new(peer);
    let mut line = String::new();
    reader.read_line(&mut line).ok()?;
    let mut words = line.split(' ');
    let (method, path) = (words.next()?.to_owned(), words.next()?.to_owned());
    let (mut headers, mut length) = (Vec::new(), 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? <= 2 {
            break;
        }
        let (name, value) = line.trim_end().split_once(':')?;
        let (name, value) = (name.to_ascii_lowercase(), value.trim().to_owned());
        if name == "content-length" {
            length = value.parse().ok()?;
        }
        if !OTHERS.contains(&name.as_str()) {
            headers.push((name, value));
        }
    }
    headers.sort();
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some(Seen { method, path, headers, body: String::from_utf8_lossy(&body).into_owned() })
}

fn answer(mut peer: TcpStream, desks: &Desks) -> Option<()> {
    let _ = peer.set_nodelay(true);
    let mut asked = read(&peer)?;
    let (id, path) = {
        let path = asked.path.strip_prefix('/')?;
        let end = path.find(['/', '?']).unwrap_or(path.len());
        (path[..end].to_owned(), path[end..].to_owned())
    };
    let desk = desks.lock().unwrap().get(&id)?.clone();
    let mut reply = {
        let mut desk = desk.lock().unwrap();
        if path == "/seen" {
            Reply::new(200, serde_json::to_vec(&std::mem::take(&mut desk.seen)).unwrap())
        } else {
            asked.path = path;
            let before = desk.seen.len();
            desk.seen.push(asked.clone());
            (desk.script)(&asked, before)
        }
    };
    for (_, value) in &mut reply.headers {
        *value = value.replace("{here}", &format!("/{id}"));
    }
    if let Some(rest) = reply.body.strip_prefix(b"{base}") {
        let base = format!("http://{}/{id}", peer.local_addr().ok()?);
        reply.body = String::from_utf8_lossy(rest).replace("{base}", &base).into_bytes();
    }
    let _ = send(&mut peer, &reply);
    // Lets the other side read all of it before the connection ends.
    let _ = peer.shutdown(std::net::Shutdown::Write);
    let _ = peer.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = peer.read(&mut [0; 64]);
    Some(())
}

fn send(peer: &mut TcpStream, reply: &Reply) -> std::io::Result<()> {
    // Without a type the Mac keeps back the head until 512 bytes came, to guess one.
    let mut head = format!("HTTP/1.1 {} Said\r\nconnection: close\r\ncontent-type: application/octet-stream\r\n", reply.status);
    for (name, value) in &reply.headers {
        head += &format!("{name}: {value}\r\n");
    }
    let chunks = matches!(reply.end, End::Chunks | End::CutChunks(_));
    let body = match reply.end {
        End::Cut(n) | End::CutChunks(n) => &reply.body[..n.min(reply.body.len())],
        _ => &reply.body[..],
    };
    if chunks {
        head += "transfer-encoding: chunked\r\n";
    } else if reply.end != End::Open {
        head += &format!("content-length: {}\r\n", reply.body.len());
    }
    peer.write_all(format!("{head}\r\n").as_bytes())?;
    for piece in body.chunks(body.len().div_ceil(reply.pieces).max(1)) {
        std::thread::sleep(reply.pause);
        if chunks {
            peer.write_all(format!("{:x}\r\n", piece.len()).as_bytes())?;
        }
        peer.write_all(piece)?;
        if chunks {
            peer.write_all(b"\r\n")?;
        }
    }
    if matches!(reply.end, End::Cut(_) | End::CutChunks(_)) {
        // The Mac may drop what came right before a break, so that gets the time to be read.
        std::thread::sleep(Duration::from_millis(20));
    }
    match reply.end {
        End::Chunks => peer.write_all(b"0\r\n\r\n"),
        End::CutChunks(_) => peer.write_all(b"5\r\nab"),
        _ => Ok(()),
    }
}

/// A result of one side, with what it was asked for on the way.
#[derive(Serialize)]
pub struct Told<T> {
    pub value: Option<T>,
    pub said: String,
    pub seen: Vec<Seen>,
}

impl<T> Told<T> {
    pub fn new(result: Result<T, inflect_core::InflectError>, seen: Vec<Seen>) -> Self {
        match result {
            Ok(value) => Self { value: Some(value), said: String::new(), seen },
            Err(why) => Self { value: None, said: plain(&why.to_string()), seen },
        }
    }
}

/// What follows one of these is in the words of the library that found the fault. The Blood side
/// has the same list in `wire.blood`.
const STARTS: &[&str] = &[
    "invalid provider base URL",
    "invalid UTF-8 in SSE stream",
    "malformed OpenAI-compatible SSE chunk: ",
    "malformed Anthropic SSE event: ",
    "malformed Gemini SSE chunk: ",
    "invalid UTF-8 in URL path '", "invalid model catalog json: ", "invalid Hugging Face JSON from '",
    "corrupt model manifest '",
    "failed to open GGUF '",
    "cannot access '",
    " margin), only ",
];

/// A connection that breaks early may break before the system hands over the head of the answer, so
/// these are one.
const BREAKS: &[&str] = &["HTTP request failed for '", "HTTP request failed: ", "failed reading response stream: ", "failed reading Hugging Face response: ", "stream read error for '", "failed reading GGUF prefix from '"];
pub const BROKE: &str = "the connection broke";

pub fn plain(text: &str) -> String {
    for start in BREAKS {
        if let Some(at) = text.find(start) {
            return text[..at].to_owned() + BROKE;
        }
    }
    let ends = STARTS.iter().filter_map(|start| Some(text.find(start)? + start.len()));
    text[..ends.min().unwrap_or(text.len())].to_owned()
}
