use crate::framing::{FrameError, read_frame, write_frame_parts, write_frame_with_f32_le};
use inflect_core::{InflectError, LiveText, ModelCapabilities, Result, SttOptions, Transcript};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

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
const TAG_STREAM_NAMES: u8 = 0x10;

const TAG_LOADED: u8 = 0x81;
const TAG_WARMED_UP: u8 = 0x82;
const TAG_ACK: u8 = 0x83;
const TAG_TRANSCRIPT: u8 = 0x84;
const TAG_STREAM_BEGUN: u8 = 0x85;
const TAG_STREAM_ACK: u8 = 0x86;
const TAG_STREAM_LIVE: u8 = 0x89;
const TAG_LEARNED_VOICE: u8 = 0x8A;
const TAG_ERROR: u8 = 0xFF;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadedInfo {
    pub capabilities: ModelCapabilities,
    pub arch: String,
    pub variant: String,
    pub backend: String,
}

impl LoadedInfo {
    /// Whether this model is sent audio while the key is held.
    ///
    /// Whisper is not. It encodes a fixed 30 s window that cannot be interrupted, so nothing
    /// can be decoded ahead of release. Streamed, it also lost its punctuation on long
    /// recordings: of ten dictations of 27 to 46 s, seven came back without a comma or a
    /// capital, against none when the whole recording was decoded at release.
    pub fn streams_while_recording(&self) -> bool {
        self.arch != "whisper"
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WireErrorKind {
    NoModel,
    Stt,
    Io,
    Audio,
    /// An `Interrupt` ended the pass. The helper and its model are fine.
    Interrupted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireError {
    pub kind: WireErrorKind,
    pub message: String,
}

impl WireError {
    pub fn from_inflect(err: &InflectError) -> Self {
        match err {
            InflectError::NoModel => Self {
                kind: WireErrorKind::NoModel,
                message: err.to_string(),
            },
            InflectError::Audio(msg) => Self {
                kind: WireErrorKind::Audio,
                message: msg.clone(),
            },
            InflectError::Io(msg) => Self {
                kind: WireErrorKind::Io,
                message: msg.clone(),
            },
            InflectError::Stt(msg) => Self {
                kind: WireErrorKind::Stt,
                message: msg.clone(),
            },
            other => Self {
                kind: WireErrorKind::Stt,
                message: other.to_string(),
            },
        }
    }

    pub fn into_inflect(self) -> InflectError {
        match self.kind {
            WireErrorKind::NoModel => InflectError::NoModel,
            WireErrorKind::Audio => InflectError::Audio(self.message),
            WireErrorKind::Io => InflectError::Io(self.message),
            WireErrorKind::Stt | WireErrorKind::Interrupted => InflectError::Stt(self.message),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Request {
    Load {
        model_path: String,
    },
    WarmUp {
        model_path: String,
    },
    TranscribeBegin {
        opts: SttOptions,
    },
    TranscribeChunk {
        samples: Vec<f32>,
    },
    TranscribeFinish,
    StreamBegin {
        stream_id: u64,
        opts: SttOptions,
    },
    StreamFeed {
        stream_id: u64,
        samples: Vec<f32>,
    },
    /// Names to listen for in what the stream decodes from here on.
    StreamNames {
        stream_id: u64,
        names: Vec<String>,
    },
    StreamFinish {
        stream_id: u64,
    },
    StreamAbort {
        stream_id: u64,
    },
    Shutdown,
    /// Ends the pass of the transcription begun last, which then answers with an
    /// `Interrupted` error. It is read beside the request in progress and never answered.
    Interrupt,
    /// The speaker model for [`SttEngine::set_own_voice`](inflect_core::SttEngine::set_own_voice).
    /// Never answered: a helper without it works as before.
    OwnVoice {
        model_path: Option<String>,
    },
    /// The newest `LearnedVoice`, for a helper that starts anew. Never answered.
    KnownVoice {
        sound: Vec<f32>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Response {
    Loaded(LoadedInfo),
    WarmedUp,
    Ack,
    Transcript(Transcript),
    StreamBegun {
        stream_id: u64,
    },
    StreamAck {
        stream_id: u64,
    },
    /// Sent by the helper on its own whenever the stream's live text changes, between the
    /// replies to requests. It answers no request.
    StreamLive {
        stream_id: u64,
        live: LiveText,
    },
    /// Sent by the helper on its own after a dictation that told how the user sounds. It is kept
    /// in memory for the next helper. It answers no request.
    LearnedVoice {
        sound: Vec<f32>,
    },
    Error(WireError),
}

#[derive(Serialize, Deserialize)]
struct PathPayload {
    model_path: String,
}

#[derive(Serialize, Deserialize)]
struct LivePayload {
    stream_id: u64,
    live: LiveText,
}

pub fn decode_f32_le(bytes: &[u8]) -> Result<Vec<f32>> {
    let (chunks, remainder) = bytes.as_chunks::<4>();
    if !remainder.is_empty() {
        return Err(InflectError::Stt(format!(
            "audio payload byte length {} is not a multiple of 4",
            bytes.len()
        )));
    }
    let mut out = Vec::with_capacity(chunks.len());
    for &chunk in chunks {
        out.push(f32::from_le_bytes(chunk));
    }
    Ok(out)
}

pub fn write_request(
    writer: &mut impl Write,
    request: &Request,
    max_frame_bytes: usize,
) -> std::result::Result<(), FrameError> {
    match request {
        Request::Load { model_path } => {
            let body = encode_json(&PathPayload {
                model_path: model_path.clone(),
            })?;
            write_frame_parts(writer, &[&[TAG_LOAD], &body], max_frame_bytes)
        }
        Request::WarmUp { model_path } => {
            let body = encode_json(&PathPayload {
                model_path: model_path.clone(),
            })?;
            write_frame_parts(writer, &[&[TAG_WARM_UP], &body], max_frame_bytes)
        }
        Request::TranscribeBegin { opts } => {
            let body = encode_json(opts)?;
            write_frame_parts(writer, &[&[TAG_TRANSCRIBE_BEGIN], &body], max_frame_bytes)
        }
        Request::TranscribeChunk { samples } => {
            write_transcribe_chunk(writer, samples, max_frame_bytes)
        }
        Request::TranscribeFinish => {
            write_frame_parts(writer, &[&[TAG_TRANSCRIBE_FINISH]], max_frame_bytes)
        }
        Request::StreamBegin { stream_id, opts } => {
            let id = stream_id.to_le_bytes();
            let body = encode_json(opts)?;
            write_frame_parts(writer, &[&[TAG_STREAM_BEGIN], &id, &body], max_frame_bytes)
        }
        Request::StreamFeed { stream_id, samples } => {
            write_stream_feed(writer, *stream_id, samples, max_frame_bytes)
        }
        Request::StreamNames { stream_id, names } => {
            let id = stream_id.to_le_bytes();
            let body = encode_json(names)?;
            write_frame_parts(writer, &[&[TAG_STREAM_NAMES], &id, &body], max_frame_bytes)
        }
        Request::StreamFinish { stream_id } => {
            let id = stream_id.to_le_bytes();
            write_frame_parts(writer, &[&[TAG_STREAM_FINISH], &id], max_frame_bytes)
        }
        Request::StreamAbort { stream_id } => {
            let id = stream_id.to_le_bytes();
            write_frame_parts(writer, &[&[TAG_STREAM_ABORT], &id], max_frame_bytes)
        }
        Request::Shutdown => write_frame_parts(writer, &[&[TAG_SHUTDOWN]], max_frame_bytes),
        Request::Interrupt => write_frame_parts(writer, &[&[TAG_INTERRUPT]], max_frame_bytes),
        Request::OwnVoice { model_path } => {
            let body = encode_json(model_path)?;
            write_frame_parts(writer, &[&[TAG_OWN_VOICE], &body], max_frame_bytes)
        }
        Request::KnownVoice { sound } => {
            write_frame_with_f32_le(writer, &[TAG_KNOWN_VOICE], sound, max_frame_bytes)
        }
    }
}

/// Write a `StreamFeed` frame directly from a borrowed PCM slice without cloning samples.
pub fn write_stream_feed(
    writer: &mut impl Write,
    stream_id: u64,
    samples: &[f32],
    max_frame_bytes: usize,
) -> std::result::Result<(), FrameError> {
    let mut prefix = [0u8; 9];
    prefix[0] = TAG_STREAM_FEED;
    prefix[1..9].copy_from_slice(&stream_id.to_le_bytes());
    write_frame_with_f32_le(writer, &prefix, samples, max_frame_bytes)
}

/// Write a `TranscribeChunk` frame directly from a borrowed PCM slice without cloning samples.
pub fn write_transcribe_chunk(
    writer: &mut impl Write,
    samples: &[f32],
    max_frame_bytes: usize,
) -> std::result::Result<(), FrameError> {
    write_frame_with_f32_le(writer, &[TAG_TRANSCRIBE_CHUNK], samples, max_frame_bytes)
}

pub fn read_request(reader: &mut impl Read, max_frame_bytes: usize) -> Result<Option<Request>> {
    let Some(frame) = read_frame(reader, max_frame_bytes)? else {
        return Ok(None);
    };
    decode_request(&frame).map(Some)
}

pub fn decode_request(frame: &[u8]) -> Result<Request> {
    let (&tag, rest) = frame
        .split_first()
        .ok_or_else(|| InflectError::Stt("empty request frame".to_owned()))?;
    match tag {
        TAG_LOAD => {
            let payload: PathPayload = decode_json(rest, "Load")?;
            Ok(Request::Load {
                model_path: payload.model_path,
            })
        }
        TAG_WARM_UP => {
            let payload: PathPayload = decode_json(rest, "WarmUp")?;
            Ok(Request::WarmUp {
                model_path: payload.model_path,
            })
        }
        TAG_TRANSCRIBE_BEGIN => {
            let opts: SttOptions = decode_json(rest, "TranscribeBegin")?;
            Ok(Request::TranscribeBegin { opts })
        }
        TAG_TRANSCRIBE_CHUNK => {
            let samples = decode_f32_le(rest)?;
            Ok(Request::TranscribeChunk { samples })
        }
        TAG_TRANSCRIBE_FINISH => {
            ensure_empty(rest, "TranscribeFinish")?;
            Ok(Request::TranscribeFinish)
        }
        TAG_STREAM_BEGIN => {
            let (stream_id, tail) = split_u64(rest, "StreamBegin")?;
            let opts: SttOptions = decode_json(tail, "StreamBegin")?;
            Ok(Request::StreamBegin { stream_id, opts })
        }
        TAG_STREAM_FEED => {
            let (stream_id, tail) = split_u64(rest, "StreamFeed")?;
            let samples = decode_f32_le(tail)?;
            Ok(Request::StreamFeed { stream_id, samples })
        }
        TAG_STREAM_NAMES => {
            let (stream_id, tail) = split_u64(rest, "StreamNames")?;
            let names = decode_json(tail, "StreamNames")?;
            Ok(Request::StreamNames { stream_id, names })
        }
        TAG_STREAM_FINISH => {
            let (stream_id, tail) = split_u64(rest, "StreamFinish")?;
            ensure_empty(tail, "StreamFinish")?;
            Ok(Request::StreamFinish { stream_id })
        }
        TAG_STREAM_ABORT => {
            let (stream_id, tail) = split_u64(rest, "StreamAbort")?;
            ensure_empty(tail, "StreamAbort")?;
            Ok(Request::StreamAbort { stream_id })
        }
        TAG_SHUTDOWN => {
            ensure_empty(rest, "Shutdown")?;
            Ok(Request::Shutdown)
        }
        TAG_INTERRUPT => {
            ensure_empty(rest, "Interrupt")?;
            Ok(Request::Interrupt)
        }
        TAG_OWN_VOICE => Ok(Request::OwnVoice {
            model_path: decode_json(rest, "OwnVoice")?,
        }),
        TAG_KNOWN_VOICE => Ok(Request::KnownVoice {
            sound: decode_f32_le(rest)?,
        }),
        other => Err(InflectError::Stt(format!(
            "unknown request frame tag 0x{other:02x}"
        ))),
    }
}

pub fn write_response(
    writer: &mut impl Write,
    response: &Response,
    max_frame_bytes: usize,
) -> std::result::Result<(), FrameError> {
    match response {
        Response::Loaded(info) => {
            let body = encode_json(info)?;
            write_frame_parts(writer, &[&[TAG_LOADED], &body], max_frame_bytes)
        }
        Response::WarmedUp => write_frame_parts(writer, &[&[TAG_WARMED_UP]], max_frame_bytes),
        Response::Ack => write_frame_parts(writer, &[&[TAG_ACK]], max_frame_bytes),
        Response::Transcript(transcript) => {
            let body = encode_json(transcript)?;
            write_frame_parts(writer, &[&[TAG_TRANSCRIPT], &body], max_frame_bytes)
        }
        Response::StreamBegun { stream_id } => {
            let id = stream_id.to_le_bytes();
            write_frame_parts(writer, &[&[TAG_STREAM_BEGUN], &id], max_frame_bytes)
        }
        Response::StreamAck { stream_id } => {
            let id = stream_id.to_le_bytes();
            write_frame_parts(writer, &[&[TAG_STREAM_ACK], &id], max_frame_bytes)
        }
        Response::StreamLive { stream_id, live } => {
            let body = encode_json(&LivePayload {
                stream_id: *stream_id,
                live: live.clone(),
            })?;
            write_frame_parts(writer, &[&[TAG_STREAM_LIVE], &body], max_frame_bytes)
        }
        Response::LearnedVoice { sound } => {
            write_frame_with_f32_le(writer, &[TAG_LEARNED_VOICE], sound, max_frame_bytes)
        }
        Response::Error(err) => {
            let body = encode_json(err)?;
            write_frame_parts(writer, &[&[TAG_ERROR], &body], max_frame_bytes)
        }
    }
}

pub fn read_response(reader: &mut impl Read, max_frame_bytes: usize) -> Result<Option<Response>> {
    let Some(frame) = read_frame(reader, max_frame_bytes)? else {
        return Ok(None);
    };
    decode_response(&frame).map(Some)
}

pub fn decode_response(frame: &[u8]) -> Result<Response> {
    let (&tag, rest) = frame
        .split_first()
        .ok_or_else(|| InflectError::Stt("empty response frame".to_owned()))?;
    match tag {
        TAG_LOADED => Ok(Response::Loaded(decode_json(rest, "Loaded")?)),
        TAG_WARMED_UP => {
            ensure_empty(rest, "WarmedUp")?;
            Ok(Response::WarmedUp)
        }
        TAG_ACK => {
            ensure_empty(rest, "Ack")?;
            Ok(Response::Ack)
        }
        TAG_TRANSCRIPT => Ok(Response::Transcript(decode_json(rest, "Transcript")?)),
        TAG_STREAM_BEGUN => {
            let (stream_id, tail) = split_u64(rest, "StreamBegun")?;
            ensure_empty(tail, "StreamBegun")?;
            Ok(Response::StreamBegun { stream_id })
        }
        TAG_STREAM_ACK => {
            let (stream_id, tail) = split_u64(rest, "StreamAck")?;
            ensure_empty(tail, "StreamAck")?;
            Ok(Response::StreamAck { stream_id })
        }
        TAG_STREAM_LIVE => {
            let payload: LivePayload = decode_json(rest, "StreamLive")?;
            Ok(Response::StreamLive {
                stream_id: payload.stream_id,
                live: payload.live,
            })
        }
        TAG_LEARNED_VOICE => Ok(Response::LearnedVoice {
            sound: decode_f32_le(rest)?,
        }),
        TAG_ERROR => Ok(Response::Error(decode_json(rest, "Error")?)),
        other => Err(InflectError::Stt(format!(
            "unknown response frame tag 0x{other:02x}"
        ))),
    }
}

fn split_u64<'a>(bytes: &'a [u8], label: &str) -> Result<(u64, &'a [u8])> {
    if bytes.len() < 8 {
        return Err(InflectError::Stt(format!(
            "{label} frame truncated before 8-byte stream id"
        )));
    }
    let id = u64::from_le_bytes(bytes[..8].try_into().expect("8 bytes"));
    Ok((id, &bytes[8..]))
}

fn ensure_empty(bytes: &[u8], label: &str) -> Result<()> {
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(InflectError::Stt(format!(
            "{label} frame had {} unexpected trailing bytes",
            bytes.len()
        )))
    }
}

fn encode_json<T: Serialize>(value: &T) -> std::result::Result<Vec<u8>, FrameError> {
    serde_json::to_vec(value)
        .map_err(|err| FrameError::Io(std::io::ErrorKind::InvalidData, err.to_string()))
}

fn decode_json<T: for<'de> Deserialize<'de>>(bytes: &[u8], label: &str) -> Result<T> {
    serde_json::from_slice(bytes)
        .map_err(|err| InflectError::Stt(format!("malformed {label} payload: {err}")))
}
