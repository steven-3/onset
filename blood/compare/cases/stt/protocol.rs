//! The frames between Onset and the speech helper, byte for byte. What one side writes the other
//! has to read and write again the same.

use crate::table::Module;
use crate::texts::Random;
use inflect_core::{InflectError, LiveText, ModelCapabilities, Segment, SttOptions, Transcript};
use open_stt::framing::{read_frame, write_frame};
use open_stt::protocol::*;
use serde_json::{Value, json};

const MAX: usize = 4_000;

fn text(texts: &[String], random: &mut Random) -> String {
    random.pick(texts).clone()
}

fn some(texts: &[String], random: &mut Random) -> Vec<String> {
    (0..random.below(4)).map(|_| text(texts, random)).collect()
}

fn sound(random: &mut Random) -> Vec<f32> {
    (0..random.below(40)).map(|_| f32::from_bits(random.next() as u32)).collect()
}

fn options(texts: &[String], random: &mut Random) -> SttOptions {
    SttOptions {
        language: random.one_in(2).then(|| text(texts, random)),
        hints: some(texts, random),
        names: some(texts, random),
        word_timings: random.one_in(2),
        without_slips: random.one_in(2),
        live_preview: random.one_in(2),
    }
}

fn request(texts: &[String], random: &mut Random) -> Request {
    let stream_id = random.next() >> random.below(64);
    match random.below(14) {
        0 => Request::Load { model_path: text(texts, random) },
        1 => Request::WarmUp { model_path: text(texts, random) },
        2 => Request::TranscribeBegin { opts: options(texts, random) },
        3 => Request::TranscribeChunk { samples: sound(random) },
        4 => Request::TranscribeFinish,
        5 => Request::StreamBegin { stream_id, opts: options(texts, random) },
        6 => Request::StreamFeed { stream_id, samples: sound(random) },
        7 => Request::StreamNames { stream_id, names: some(texts, random) },
        8 => Request::StreamFinish { stream_id },
        9 => Request::StreamAbort { stream_id },
        10 => Request::Shutdown,
        11 => Request::Interrupt,
        12 => Request::OwnVoice { model_path: random.one_in(2).then(|| text(texts, random)) },
        _ => Request::KnownVoice { sound: sound(random) },
    }
}

fn response(texts: &[String], random: &mut Random) -> Response {
    let stream_id = random.next() >> random.below(64);
    match random.below(9) {
        0 => Response::Loaded(LoadedInfo {
            capabilities: ModelCapabilities { vocabulary_hints: random.one_in(2), word_timings: random.one_in(2), streaming: random.one_in(2) },
            arch: text(texts, random),
            variant: text(texts, random),
            backend: text(texts, random),
        }),
        1 => Response::WarmedUp,
        2 => Response::Ack,
        3 => Response::Transcript(Transcript {
            text: text(texts, random),
            segments: (0..random.below(3))
                .map(|_| Segment { text: text(texts, random), start_ms: random.next() as u32, end_ms: random.next() as u32, confidence: random.one_in(2).then(|| random.fraction() as f32) })
                .collect(),
            language: random.one_in(2).then(|| text(texts, random)),
            audio_ms: random.next() as u32,
            infer_ms: random.next() as u32,
        }),
        4 => Response::StreamBegun { stream_id },
        5 => Response::StreamAck { stream_id },
        6 => Response::StreamLive {
            stream_id,
            live: LiveText { revision: random.next(), shown: random.one_in(2).then(|| text(texts, random)), settled: random.one_in(2).then(|| text(texts, random)) },
        },
        7 => Response::LearnedVoice { sound: sound(random) },
        _ => Response::Error(WireError::from_inflect(&match random.below(5) {
            0 => InflectError::NoModel,
            1 => InflectError::Audio(text(texts, random)),
            2 => InflectError::Io(text(texts, random)),
            3 => InflectError::Stt(text(texts, random)),
            _ => InflectError::NotImplemented("a thing".to_owned()),
        })),
    }
}

/// `frames` one after the other, now and then with a mistake in them.
fn pipe(frames: Vec<Vec<u8>>, random: &mut Random) -> Vec<u8> {
    let mut all = Vec::new();
    for mut frame in frames {
        match random.below(12) {
            0 => frame[0] = random.next() as u8,
            1 => frame.truncate(random.below(frame.len() + 1)),
            2 => frame.push(random.next() as u8),
            3 => {
                let at = random.below(frame.len());
                frame[at] = random.next() as u8;
            }
            _ => {}
        }
        all.extend((frame.len() as u32).to_le_bytes());
        all.extend(frame);
    }
    if random.one_in(6) {
        all.truncate(random.below(all.len() + 1));
    }
    if random.one_in(12) {
        all.extend((random.next() as u32).to_le_bytes());
    }
    all
}

/// Every frame, written again, and why the pipe ended. The words of serde about broken JSON are its
/// own.
fn read(pipe: &[u8], again: impl Fn(&[u8]) -> Result<Vec<u8>, InflectError>) -> Value {
    let mut left = pipe;
    let mut frames = Vec::new();
    loop {
        let frame = match read_frame(&mut left, MAX) {
            Ok(Some(frame)) => frame,
            Ok(None) => return json!({"frames": frames, "ended": ""}),
            Err(why) => return json!({"frames": frames, "ended": InflectError::from(why).to_string()}),
        };
        frames.push(again(&frame).map_or_else(|why| json!({"said": why.to_string().split(" payload: ").next().unwrap(), "bytes": []}), |bytes| json!({"said": "", "bytes": bytes})));
    }
}

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let texts = module.texts();
    let body = |framed: Vec<u8>| framed[4..].to_vec();
    let requests: Vec<Vec<u8>> = (0..12_000)
        .map(|_| {
            let frames = (0..random.below(5)).map(|_| {
                let mut out = Vec::new();
                write_request(&mut out, &request(&texts, &mut random), 1 << 26).unwrap();
                body(out)
            });
            let frames = frames.collect();
            pipe(frames, &mut random)
        })
        .collect();
    module.case("requests", requests, |bytes| {
        read(bytes, |frame| {
            let mut out = Vec::new();
            write_request(&mut out, &decode_request(frame)?, 1 << 26)?;
            Ok(out)
        })
    });
    let responses: Vec<Vec<u8>> = (0..12_000)
        .map(|_| {
            let frames = (0..random.below(5)).map(|_| {
                let mut out = Vec::new();
                write_response(&mut out, &response(&texts, &mut random), 1 << 26).unwrap();
                body(out)
            });
            let frames = frames.collect();
            pipe(frames, &mut random)
        })
        .collect();
    module.case("responses", responses, |bytes| {
        read(bytes, |frame| {
            let mut out = Vec::new();
            write_response(&mut out, &decode_response(frame)?, 1 << 26)?;
            Ok(out)
        })
    });
    module.case("oversized", [0, 1, MAX - 1, MAX, MAX + 1], |&long| {
        let mut out = Vec::new();
        write_frame(&mut out, &vec![7; long], MAX).map(|()| out).map_err(|why| why.to_string()).map_or_else(|why| json!({"said": why, "long": 0}), |out| json!({"said": "", "long": out.len()}))
    });
}
