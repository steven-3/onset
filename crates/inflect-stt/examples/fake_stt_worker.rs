//! Test-only fake `inflect-stt-worker` binary for `crates/inflect-stt/tests/proxy_failures.rs`.
//!
//! Built as a Cargo example so `cargo test` builds it alongside the test suite while release
//! binary builds (`cargo build --release --bins` / `cargo build --release --workspace`) exclude it.

use inflect_core::{ModelCapabilities, Transcript};
use inflect_stt::framing::DEFAULT_MAX_FRAME_BYTES;
use inflect_stt::protocol::{LoadedInfo, Response, WireError, WireErrorKind, write_response};
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process;
use std::thread;
use std::time::Duration;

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
const TAG_OWN_VOICE: u8 = 0x0E;
const TAG_KNOWN_VOICE: u8 = 0x0F;
const TAG_STREAM_LIVE: u8 = 0x89;
const TAG_LEARNED_VOICE: u8 = 0x8A;

/// In the "interruptible" and "deaf" modes, a pass on more than a second of audio runs until it
/// is interrupted ("interruptible") or for a minute whatever it is sent ("deaf").
const LONG_PASS_SAMPLES: usize = 16_000;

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

fn read_raw_frame(reader: &mut impl Read) -> Option<Vec<u8>> {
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

fn send_response(writer: &mut impl Write, response: &Response) {
    if write_response(writer, response, DEFAULT_MAX_FRAME_BYTES).is_err() {
        process::exit(0);
    }
}

fn send_error(writer: &mut impl Write, message: impl Into<String>) {
    send_response(
        writer,
        &Response::Error(WireError {
            kind: WireErrorKind::Stt,
            message: message.into(),
        }),
    );
}

/// Pushes a stream's live text, as the helper does whenever it changes. Written byte by byte,
/// not with the production encoder, so a change to the wire format on either side fails the
/// test that reads it.
fn push_live(writer: &mut impl Write, stream_id: u64, revision: usize, shown: &str) {
    let body = format!(
        "{{\"stream_id\":{stream_id},\"live\":{{\"revision\":{revision},\
         \"shown\":\"{shown}\",\"settled\":null}}}}"
    );
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.extend_from_slice(&(1 + body.len() as u32).to_le_bytes());
    frame.push(TAG_STREAM_LIVE);
    frame.extend_from_slice(body.as_bytes());
    if writer
        .write_all(&frame)
        .and_then(|()| writer.flush())
        .is_err()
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

fn write_marker(marker_file: &str, text: &str) {
    if !marker_file.is_empty() {
        let _ = fs::write(marker_file, text);
    }
}

/// Adds a line to the marker file, for a test that reads what the helper was sent and when.
fn note(marker_file: &str, line: &str) {
    if marker_file.is_empty() {
        return;
    }
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(marker_file)
    {
        let _ = writeln!(file, "{line}");
    }
}

/// `--self-check` prints `ready` and a hash of this file, then exits. A test runs it first, to
/// know that this binary starts and was built from the source the test was built with.
fn self_check() -> ! {
    println!(
        "ready {:016x}",
        source_hash(include_bytes!("fake_stt_worker.rs"))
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
    let args: Vec<String> = env::args().collect();
    let mode = args.get(1).map(String::as_str).unwrap_or("happy");
    if mode == "--self-check" {
        self_check();
    }
    let marker_file = args.get(2).map(String::as_str).unwrap_or("");
    let holds_long_passes = matches!(mode, "interruptible" | "deaf");

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    let mut active_stream: Option<u64> = None;
    let mut stream_samples: usize = 0;
    let mut feed_count: usize = 0;
    let mut live_preview = false;
    // The stream begun last, which may have ended.
    let mut last_stream: Option<u64> = None;
    let mut transcribe_samples: usize = 0;
    let mut interrupted = false;

    while let Some(frame) = read_raw_frame(&mut reader) {
        let Some((&tag, rest)) = frame.split_first() else {
            send_error(&mut writer, "empty frame");
            continue;
        };

        match tag {
            TAG_LOAD => match mode {
                "hang_on_load" => {
                    thread::sleep(Duration::from_secs(60));
                    process::exit(0);
                }
                "partial_on_load" => {
                    let _ = writer.write_all(&200_u32.to_le_bytes());
                    let _ = writer.write_all(b"short");
                    let _ = writer.flush();
                    process::exit(0);
                }
                "oversized_on_load" => {
                    let _ = writer.write_all(&0xFFFF_FFFF_u32.to_le_bytes());
                    let _ = writer.flush();
                    process::exit(0);
                }
                _ => {
                    let info = LoadedInfo {
                        capabilities: ModelCapabilities {
                            vocabulary_hints: true,
                            word_timings: true,
                            streaming: mode != "whisper",
                        },
                        arch: if mode == "whisper" {
                            "whisper".to_owned()
                        } else {
                            "fake".to_owned()
                        },
                        variant: "fake-v1".to_owned(),
                        backend: "cpu".to_owned(),
                    };
                    send_response(&mut writer, &Response::Loaded(info));
                }
            },
            TAG_WARM_UP => {
                if mode == "hang_on_warmup" {
                    thread::sleep(Duration::from_secs(60));
                    process::exit(0);
                }
                send_response(&mut writer, &Response::WarmedUp);
            }
            TAG_TRANSCRIBE_BEGIN => {
                if mode == "close_stdout_on_transcribe" {
                    // Closes its output and stays alive, as a helper whose pipe broke would.
                    #[cfg(unix)]
                    // SAFETY: fd 1 is this process's stdout; nothing writes to it after this.
                    unsafe {
                        libc::close(1);
                    }
                    thread::sleep(Duration::from_secs(5));
                    process::exit(0);
                }
                if holds_long_passes {
                    note(marker_file, "begin");
                }
                transcribe_samples = 0;
                interrupted = false;
                send_response(&mut writer, &Response::Ack);
            }
            TAG_TRANSCRIBE_CHUNK => {
                transcribe_samples += rest.len() / 4;
                send_response(&mut writer, &Response::Ack);
            }
            TAG_TRANSCRIBE_FINISH => {
                if mode == "die_on_transcribe" {
                    process::exit(9);
                }
                // Live text for a dictation that already ended, pushed late, in the middle of a
                // pass. The proxy must keep it away from the pass and from the next dictation.
                if let Some(sid) = last_stream.filter(|_| live_preview && active_stream.is_none()) {
                    push_live(
                        &mut writer,
                        sid,
                        feed_count + 1,
                        &format!("late:{transcribe_samples}"),
                    );
                    note(marker_file, "late live");
                }
                if holds_long_passes && transcribe_samples > LONG_PASS_SAMPLES {
                    note(marker_file, "transcribing");
                    if mode == "deaf" {
                        thread::sleep(Duration::from_secs(60));
                        process::exit(0);
                    }
                    // The real helper reads an `Interrupt` beside the pass in progress.
                    while !interrupted {
                        let Some(frame) = read_raw_frame(&mut reader) else {
                            process::exit(0);
                        };
                        if frame.first() == Some(&TAG_INTERRUPT) {
                            note(marker_file, "interrupt");
                            interrupted = true;
                        }
                    }
                    send_response(
                        &mut writer,
                        &Response::Error(WireError {
                            kind: WireErrorKind::Interrupted,
                            message: "the pass was interrupted".to_owned(),
                        }),
                    );
                    continue;
                }
                let transcript = Transcript {
                    text: format!("samples={transcribe_samples}"),
                    segments: Vec::new(),
                    language: Some("en".to_owned()),
                    audio_ms: (transcribe_samples as u64 * 1000 / 16_000) as u32,
                    infer_ms: 1,
                };
                send_response(&mut writer, &Response::Transcript(transcript));
            }
            TAG_STREAM_BEGIN => {
                let sid = read_stream_id(rest);
                if mode == "whisper" {
                    write_marker(marker_file, "stream-begin\n");
                    send_error(&mut writer, "this model was asked for a stream");
                    continue;
                }
                active_stream = Some(sid);
                last_stream = Some(sid);
                stream_samples = 0;
                feed_count = 0;
                // Read from the JSON text, not with the production decoder, for the same reason
                // the live frame below is written by hand.
                live_preview =
                    String::from_utf8_lossy(&rest[8..]).contains("\"live_preview\":true");
                send_response(&mut writer, &Response::StreamBegun { stream_id: sid });
            }
            TAG_STREAM_FEED => {
                let sid = read_stream_id(rest);
                feed_count += 1;
                stream_samples += (rest.len() - 8) / 4;
                if mode == "die_mid_dictation" && feed_count == 2 {
                    process::exit(42);
                }
                match mode {
                    "partial_on_feed" => {
                        let _ = writer.write_all(&500_u32.to_le_bytes());
                        let _ = writer.write_all(b"abc");
                        let _ = writer.flush();
                        process::exit(0);
                    }
                    "oversized_on_feed" => {
                        let _ = writer.write_all(&(10_u32 * 1024 * 1024).to_le_bytes());
                        let _ = writer.flush();
                        process::exit(0);
                    }
                    "hang_on_feed" => {
                        thread::sleep(Duration::from_secs(60));
                        process::exit(0);
                    }
                    _ if !live_preview => {
                        send_response(&mut writer, &Response::StreamAck { stream_id: sid });
                    }
                    _ => {
                        // Asked for previews, the helper pushes live text whenever it changes,
                        // here between a feed and its reply.
                        push_live(
                            &mut writer,
                            sid,
                            feed_count,
                            &format!("live:{stream_samples}"),
                        );
                        send_response(&mut writer, &Response::StreamAck { stream_id: sid });
                    }
                }
            }
            TAG_STREAM_FINISH => {
                let sid = read_stream_id(rest);
                if mode == "slow" {
                    thread::sleep(Duration::from_millis(700));
                }
                if mode == "hang_on_finish" {
                    thread::sleep(Duration::from_secs(60));
                    process::exit(0);
                }
                if active_stream != Some(sid) {
                    send_error(&mut writer, "no matching active stream");
                    continue;
                }
                active_stream = None;
                let transcript = Transcript {
                    text: format!("stream={stream_samples}"),
                    segments: Vec::new(),
                    language: Some("en".to_owned()),
                    audio_ms: (stream_samples as u64 * 1000 / 16_000) as u32,
                    infer_ms: 2,
                };
                send_response(&mut writer, &Response::Transcript(transcript));
                if mode == "own_voice" {
                    // Two samples, 0.5 and -0.5, written by hand like the live text.
                    let mut frame = vec![9, 0, 0, 0, TAG_LEARNED_VOICE];
                    frame.extend_from_slice(&[0, 0, 0, 0x3F, 0, 0, 0, 0xBF]);
                    let sent = writer.write_all(&frame).and_then(|()| writer.flush());
                    if sent.is_err() {
                        process::exit(0);
                    }
                }
            }
            TAG_INTERRUPT => {
                // Never answered, like the real helper: it ends the pass in progress, if any.
                if holds_long_passes {
                    note(marker_file, "interrupt");
                }
                interrupted = true;
            }
            // Never answered, like the real helper.
            TAG_OWN_VOICE => note(marker_file, &String::from_utf8_lossy(rest)),
            TAG_KNOWN_VOICE => note(marker_file, &format!("voice {rest:?}")),
            TAG_STREAM_ABORT => {
                active_stream = None;
                send_response(&mut writer, &Response::Ack);
            }
            TAG_SHUTDOWN => {
                write_marker(marker_file, "shutdown-exit\n");
                send_response(&mut writer, &Response::Ack);
                process::exit(0);
            }
            other => {
                send_error(&mut writer, format!("unknown tag {other}"));
            }
        }
    }

    write_marker(marker_file, "eof-exit\n");
}
