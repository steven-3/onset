//! Test-only fake `inflect-stt-worker` binary for `crates/inflect-cli/tests/cli_bench.rs`.
//!
//! Built as a Cargo example so `cargo test` builds it alongside the test suite while release
//! binary builds (`cargo build --release --bins` / `cargo build --release --workspace`) exclude it.

use serde_json::json;
use std::env;
use std::io::{self, Read, Write};
use std::process;

const TAG_LOAD: u8 = 0x01;
const TAG_WARM_UP: u8 = 0x02;
const TAG_TRANSCRIBE_BEGIN: u8 = 0x03;
const TAG_TRANSCRIBE_CHUNK: u8 = 0x04;
const TAG_TRANSCRIBE_FINISH: u8 = 0x05;
const TAG_STREAM_BEGIN: u8 = 0x06;
const TAG_STREAM_FEED: u8 = 0x07;
const TAG_STREAM_FINISH: u8 = 0x09;
const TAG_STREAM_ABORT: u8 = 0x0A;
const TAG_SHUTDOWN: u8 = 0x0B;
const TAG_INTERRUPT: u8 = 0x0D;

const TAG_LOADED: u8 = 0x81;
const TAG_WARMED_UP: u8 = 0x82;
const TAG_ACK: u8 = 0x83;
const TAG_TRANSCRIPT: u8 = 0x84;
const TAG_STREAM_BEGUN: u8 = 0x85;
const TAG_STREAM_ACK: u8 = 0x86;
const TAG_STREAM_LIVE: u8 = 0x89;
const TAG_ERROR: u8 = 0xFF;

fn read_exact_or_eof(reader: &mut impl Read, buf: &mut [u8]) -> Option<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match reader.read(&mut buf[filled..]) {
            Ok(0) => {
                return if filled == 0 { None } else { Some(false) };
            }
            Ok(n) => filled += n,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Some(false),
        }
    }
    Some(true)
}

fn read_frame(reader: &mut impl Read) -> Option<Vec<u8>> {
    let mut hdr = [0u8; 4];
    match read_exact_or_eof(reader, &mut hdr) {
        None => return None,
        Some(false) => process::exit(2),
        Some(true) => {}
    }
    let len = u32::from_le_bytes(hdr) as usize;
    let mut body = vec![0u8; len];
    if len > 0 && read_exact_or_eof(reader, &mut body) != Some(true) {
        process::exit(2);
    }
    Some(body)
}

fn write_frame(writer: &mut impl Write, tag: u8, body: &[u8]) {
    let total = u32::try_from(1 + body.len()).expect("frame length fits u32");
    if writer.write_all(&total.to_le_bytes()).is_err()
        || writer.write_all(&[tag]).is_err()
        || writer.write_all(body).is_err()
        || writer.flush().is_err()
    {
        process::exit(0);
    }
}

fn read_stream_id(rest: &[u8]) -> u64 {
    if rest.len() < 8 {
        process::exit(2);
    }
    u64::from_le_bytes(rest[..8].try_into().expect("8-byte stream id"))
}

/// `--self-check` prints `ready` and a hash of this file, then exits. A test runs it first, to
/// know that this binary starts and was built from the source the test was built with.
fn self_check() -> ! {
    println!(
        "ready {:016x}",
        source_hash(include_bytes!("fake_stt_bench_worker.rs"))
    );
    process::exit(0)
}

/// FNV-1a, enough to tell two versions of a file apart.
fn source_hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn main() {
    if env::args().nth(1).as_deref() == Some("--self-check") {
        self_check();
    }
    let reply_text = env::var("FAKE_STT_TEXT")
        .unwrap_or_else(|_| "um open note secret and check the crawl errors".to_owned());

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    let mut transcribe_samples: usize = 0;
    let mut stream_samples: usize = 0;
    let mut feeds: u64 = 0;
    let mut live_preview = false;

    while let Some(frame) = read_frame(&mut reader) {
        let Some((&tag, rest)) = frame.split_first() else {
            let err = serde_json::to_vec(&json!({
                "kind": "Stt",
                "message": "empty frame",
            }))
            .expect("serialize error");
            write_frame(&mut writer, TAG_ERROR, &err);
            continue;
        };

        match tag {
            TAG_LOAD => {
                let info = serde_json::to_vec(&json!({
                    "capabilities": {
                        "vocabulary_hints": true,
                        "word_timings": true,
                        "streaming": false,
                    },
                    "arch": "fake",
                    "variant": "fake-v1",
                    "backend": "cpu",
                }))
                .expect("serialize loaded");
                write_frame(&mut writer, TAG_LOADED, &info);
            }
            TAG_WARM_UP => {
                write_frame(&mut writer, TAG_WARMED_UP, &[]);
            }
            TAG_TRANSCRIBE_BEGIN => {
                transcribe_samples = 0;
                write_frame(&mut writer, TAG_ACK, &[]);
            }
            TAG_TRANSCRIBE_CHUNK => {
                transcribe_samples += rest.len() / 4;
                write_frame(&mut writer, TAG_ACK, &[]);
            }
            TAG_TRANSCRIBE_FINISH => {
                let tx = serde_json::to_vec(&json!({
                    "text": reply_text,
                    "segments": [],
                    "language": "en",
                    "audio_ms": (transcribe_samples as u64 * 1000 / 16_000) as u32,
                    "infer_ms": 12,
                }))
                .expect("serialize transcript");
                write_frame(&mut writer, TAG_TRANSCRIPT, &tx);
            }
            TAG_STREAM_BEGIN => {
                let sid = read_stream_id(rest);
                stream_samples = 0;
                feeds = 0;
                live_preview =
                    String::from_utf8_lossy(&rest[8..]).contains("\"live_preview\":true");
                write_frame(&mut writer, TAG_STREAM_BEGUN, &sid.to_le_bytes());
            }
            TAG_STREAM_FEED => {
                let sid = read_stream_id(rest);
                stream_samples += (rest.len() - 8) / 4;
                feeds += 1;
                // Asked for previews, a helper pushes live text between the replies. The bench
                // never asks.
                if live_preview {
                    let live = serde_json::to_vec(&json!({
                        "stream_id": sid,
                        "live": {"revision": feeds, "shown": reply_text, "settled": null},
                    }))
                    .expect("serialize live text");
                    write_frame(&mut writer, TAG_STREAM_LIVE, &live);
                }
                write_frame(&mut writer, TAG_STREAM_ACK, &sid.to_le_bytes());
            }
            TAG_STREAM_FINISH => {
                let tx = serde_json::to_vec(&json!({
                    "text": reply_text,
                    "segments": [],
                    "language": "en",
                    "audio_ms": (stream_samples as u64 * 1000 / 16_000) as u32,
                    "infer_ms": 12,
                }))
                .expect("serialize stream transcript");
                write_frame(&mut writer, TAG_TRANSCRIPT, &tx);
            }
            TAG_STREAM_ABORT => {
                write_frame(&mut writer, TAG_ACK, &[]);
            }
            TAG_SHUTDOWN => {
                write_frame(&mut writer, TAG_ACK, &[]);
                process::exit(0);
            }
            // An interruption is not answered. This helper's passes end at once anyway.
            TAG_INTERRUPT => {}
            _ => {
                let err = serde_json::to_vec(&json!({
                    "kind": "Stt",
                    "message": "unknown tag",
                }))
                .expect("serialize error");
                write_frame(&mut writer, TAG_ERROR, &err);
            }
        }
    }
}
