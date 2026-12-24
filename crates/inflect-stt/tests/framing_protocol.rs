use inflect_core::{InflectError, LiveText, ModelCapabilities, Segment, SttOptions, Transcript};
use inflect_stt::framing::{
    DEFAULT_MAX_FRAME_BYTES, FrameError, read_frame, write_frame, write_frame_with_f32_le,
};
use inflect_stt::protocol::{
    LoadedInfo, Request, Response, WireError, WireErrorKind, decode_f32_le, read_request,
    read_response, write_request, write_response, write_stream_feed, write_transcribe_chunk,
};
use std::io::Cursor;

#[test]
fn clean_eof_at_frame_boundary_returns_none() {
    let mut cursor = Cursor::new(Vec::<u8>::new());
    let frame = read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES).expect("clean eof is Ok(None)");
    assert!(frame.is_none());
}

#[test]
fn partial_length_header_fails_with_unexpected_eof() {
    for partial_len in 1..4 {
        let mut cursor = Cursor::new(vec![0x10u8; partial_len]);
        let err = read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES)
            .expect_err("truncated header must fail");
        assert_eq!(err, FrameError::UnexpectedEof);
    }
}

#[test]
fn partial_payload_fails_with_unexpected_eof() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&100u32.to_le_bytes());
    bytes.extend_from_slice(&[0xAB; 42]);
    let mut cursor = Cursor::new(bytes);
    let err =
        read_frame(&mut cursor, DEFAULT_MAX_FRAME_BYTES).expect_err("truncated payload must fail");
    assert_eq!(err, FrameError::UnexpectedEof);
}

#[test]
fn oversized_frame_is_rejected_before_allocating() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    let mut cursor = Cursor::new(bytes);
    let err = read_frame(&mut cursor, 1024).expect_err("oversized frame must fail");
    assert_eq!(
        err,
        FrameError::Oversized {
            len: u32::MAX as usize,
            max: 1024,
        }
    );
}

#[test]
fn write_rejects_oversized_frame() {
    let mut out = Vec::new();
    let payload = vec![1u8; 200];
    let err = write_frame(&mut out, &payload, 100).expect_err("oversized write must fail");
    assert_eq!(err, FrameError::Oversized { len: 200, max: 100 });
    assert!(
        out.is_empty(),
        "must not emit partial bytes on oversized write"
    );
}

#[test]
fn zero_length_frame_round_trips() {
    let mut wire = Vec::new();
    write_frame(&mut wire, &[], 1024).expect("write empty frame");
    let mut cursor = Cursor::new(wire);
    let decoded = read_frame(&mut cursor, 1024).expect("read empty frame");
    assert_eq!(decoded, Some(Vec::new()));
    assert_eq!(read_frame(&mut cursor, 1024).expect("eof"), None);
}

#[test]
fn malformed_f32_byte_length_fails() {
    for bad_len in [1usize, 2, 3, 5, 7] {
        let err = decode_f32_le(&vec![0u8; bad_len]).expect_err("non-multiple-of-4 must fail");
        assert!(matches!(err, InflectError::Stt(_)));
    }
}

#[test]
fn unknown_request_and_response_tags_fail() {
    let mut wire = Vec::new();
    write_frame(&mut wire, &[0x77, 1, 2, 3], 1024).unwrap();
    let mut c1 = Cursor::new(wire.clone());
    assert!(matches!(
        read_request(&mut c1, 1024),
        Err(InflectError::Stt(_))
    ));

    let mut c2 = Cursor::new(wire);
    assert!(matches!(
        read_response(&mut c2, 1024),
        Err(InflectError::Stt(_))
    ));
}

#[test]
fn empty_protocol_frame_fails() {
    let mut wire = Vec::new();
    write_frame(&mut wire, &[], 1024).unwrap();
    let mut c1 = Cursor::new(wire.clone());
    assert!(matches!(
        read_request(&mut c1, 1024),
        Err(InflectError::Stt(_))
    ));
    let mut c2 = Cursor::new(wire);
    assert!(matches!(
        read_response(&mut c2, 1024),
        Err(InflectError::Stt(_))
    ));
}

#[test]
fn truncated_stream_id_in_stream_feed_fails() {
    let mut wire = Vec::new();
    // StreamFeed tag (0x07) followed by only 4 bytes instead of 8-byte stream_id.
    write_frame(&mut wire, &[0x07, 1, 2, 3, 4], 1024).unwrap();
    let mut cursor = Cursor::new(wire);
    assert!(matches!(
        read_request(&mut cursor, 1024),
        Err(InflectError::Stt(_))
    ));
}

#[test]
fn f32_le_frame_preserves_exact_bit_patterns() {
    let samples = vec![
        0.0f32,
        -0.0,
        1.0,
        -1.0,
        0.1234567,
        -0.9876543,
        f32::MIN_POSITIVE,
    ];
    let mut wire = Vec::new();
    write_frame_with_f32_le(&mut wire, &[0xAA, 0xBB], &samples, 1024).expect("write f32");
    let mut cursor = Cursor::new(wire);
    let frame = read_frame(&mut cursor, 1024).unwrap().unwrap();
    assert_eq!(&frame[..2], &[0xAA, 0xBB]);
    let decoded = decode_f32_le(&frame[2..]).expect("decode f32");
    assert_eq!(decoded.len(), samples.len());
    for (a, b) in samples.iter().zip(decoded.iter()) {
        assert_eq!(a.to_bits(), b.to_bits());
    }
}

#[test]
fn all_requests_and_responses_round_trip() {
    let opts = SttOptions {
        language: Some("en".to_owned()),
        hints: vec!["NoteSector".to_owned(), "Inflect".to_owned()],
        names: vec!["Kaitlyn".to_owned()],
        word_timings: true,
        without_slips: true,
        live_preview: true,
    };
    let samples = vec![0.25f32, -0.5, 0.75, 0.0];

    let requests = vec![
        Request::Load {
            model_path: "/tmp/model.gguf".to_owned(),
        },
        Request::WarmUp {
            model_path: "/tmp/model.gguf".to_owned(),
        },
        Request::TranscribeBegin { opts: opts.clone() },
        Request::TranscribeChunk {
            samples: samples.clone(),
        },
        Request::TranscribeFinish,
        Request::StreamBegin {
            stream_id: 42,
            opts,
        },
        Request::StreamFeed {
            stream_id: 42,
            samples: samples.clone(),
        },
        Request::StreamNames {
            stream_id: 42,
            names: vec!["Kaitlyn".to_owned(), "Thessaly Street".to_owned()],
        },
        Request::StreamFinish { stream_id: 42 },
        Request::StreamAbort { stream_id: 42 },
        Request::Shutdown,
        Request::Interrupt,
        Request::OwnVoice {
            model_path: Some("/models/voices.gguf".to_owned()),
        },
        Request::OwnVoice { model_path: None },
        Request::KnownVoice {
            sound: vec![0.5, -0.25],
        },
    ];

    let mut wire = Vec::new();
    for req in &requests {
        write_request(&mut wire, req, DEFAULT_MAX_FRAME_BYTES).expect("write request");
    }
    write_stream_feed(&mut wire, 99, &samples, DEFAULT_MAX_FRAME_BYTES).expect("write feed");
    write_transcribe_chunk(&mut wire, &samples, DEFAULT_MAX_FRAME_BYTES).expect("write chunk");

    let mut cursor = Cursor::new(wire);
    for expected in &requests {
        let got = read_request(&mut cursor, DEFAULT_MAX_FRAME_BYTES)
            .expect("read request")
            .expect("present");
        assert_eq!(&got, expected);
    }
    assert_eq!(
        read_request(&mut cursor, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Request::StreamFeed {
            stream_id: 99,
            samples: samples.clone(),
        })
    );
    assert_eq!(
        read_request(&mut cursor, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        Some(Request::TranscribeChunk { samples })
    );
    assert_eq!(
        read_request(&mut cursor, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        None
    );

    let responses = vec![
        Response::Loaded(LoadedInfo {
            capabilities: ModelCapabilities {
                vocabulary_hints: true,
                word_timings: true,
                streaming: false,
            },
            arch: "cohere_v2".to_owned(),
            variant: "cohere-transcribe-2.0-nano".to_owned(),
            backend: "MTL0".to_owned(),
        }),
        Response::WarmedUp,
        Response::Ack,
        Response::Transcript(Transcript {
            text: "Hello NoteSector.".to_owned(),
            segments: vec![Segment {
                text: "Hello".to_owned(),
                start_ms: 100,
                end_ms: 420,
                confidence: Some(0.95),
            }],
            language: Some("en".to_owned()),
            audio_ms: 3000,
            infer_ms: 52,
        }),
        Response::StreamBegun { stream_id: 42 },
        Response::StreamAck { stream_id: 42 },
        Response::LearnedVoice {
            sound: vec![0.5, -0.25],
        },
        Response::StreamLive {
            stream_id: 42,
            live: LiveText {
                revision: 3,
                shown: Some("Hello NoteSector".to_owned()),
                settled: None,
            },
        },
        Response::StreamLive {
            stream_id: 42,
            live: LiveText {
                revision: 4,
                shown: Some("Hello NoteSector.".to_owned()),
                settled: Some("Hello NoteSector.".to_owned()),
            },
        },
        Response::Error(WireError {
            kind: WireErrorKind::NoModel,
            message: "no model loaded".to_owned(),
        }),
        Response::Error(WireError {
            kind: WireErrorKind::Interrupted,
            message: "the pass was interrupted".to_owned(),
        }),
    ];

    let mut resp_wire = Vec::new();
    for resp in &responses {
        write_response(&mut resp_wire, resp, DEFAULT_MAX_FRAME_BYTES).expect("write response");
    }
    let mut resp_cursor = Cursor::new(resp_wire);
    for expected in &responses {
        let got = read_response(&mut resp_cursor, DEFAULT_MAX_FRAME_BYTES)
            .expect("read response")
            .expect("present");
        assert_eq!(&got, expected);
    }
    assert_eq!(
        read_response(&mut resp_cursor, DEFAULT_MAX_FRAME_BYTES).unwrap(),
        None
    );
}
