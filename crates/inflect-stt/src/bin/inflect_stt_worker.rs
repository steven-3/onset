use inflect_core::{InflectError, SttEngine, SttOptions, SttStream, end_process};
use inflect_stt::framing::DEFAULT_MAX_FRAME_BYTES;
use inflect_stt::native::{NativeConfig, NativeSttEngine, PassCancel};
use inflect_stt::protocol::{
    Request, Response, WireError, WireErrorKind, read_request, write_response,
};
use std::io::{self, BufReader, BufWriter};
use std::path::Path;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

enum WorkerInput {
    Request(Request),
    /// The active stream's live text changed.
    Live,
    Eof,
    Error(InflectError),
}

fn main() {
    #[cfg(windows)]
    inflect_core::windows_helper::suppress_error_dialogs();
    #[cfg(windows)]
    inflect_core::windows_helper::disable_power_throttling();

    let config = NativeConfig::from_env();
    let mut engine = NativeSttEngine::with_config(config);
    let cancel_handle = engine.cancel_handle();
    // The pass of the transcription begun last. An `Interrupt` cancels it, whether it has
    // started yet or not, so it is set before `TranscribeBegin` reaches the main loop.
    let pass_cancel = Arc::new(Mutex::new(PassCancel::new()));
    let reader_pass_cancel = pass_cancel.clone();

    let (tx, rx) = mpsc::channel::<WorkerInput>();
    let live_tx = tx.clone();
    engine.set_live_listener(Arc::new(move || {
        let _ = live_tx.send(WorkerInput::Live);
    }));
    thread::Builder::new()
        .name("inflect-stt-worker-stdin".to_owned())
        .spawn(move || {
            let stdin = io::stdin();
            let mut reader = BufReader::new(stdin.lock());
            loop {
                match read_request(&mut reader, DEFAULT_MAX_FRAME_BYTES) {
                    Ok(Some(Request::Interrupt)) => {
                        lock(&reader_pass_cancel).cancel();
                    }
                    Ok(Some(req)) => {
                        if matches!(req, Request::TranscribeBegin { .. }) {
                            *lock(&reader_pass_cancel) = PassCancel::new();
                        }
                        if tx.send(WorkerInput::Request(req)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {
                        cancel_handle.cancel();
                        let _ = tx.send(WorkerInput::Eof);
                        break;
                    }
                    Err(err) => {
                        cancel_handle.cancel();
                        let _ = tx.send(WorkerInput::Error(err));
                        break;
                    }
                }
            }
        })
        .expect("spawn worker stdin reader");

    let stdout = io::stdout();
    let mut writer = BufWriter::new(stdout.lock());

    let mut active_stream: Option<(u64, Box<dyn SttStream>)> = None;
    let mut pending_transcribe: Option<(SttOptions, Vec<f32>)> = None;
    let mut live_sent = 0u64;

    while let Ok(input) = rx.recv() {
        let req = match input {
            WorkerInput::Request(r) => r,
            WorkerInput::Live => {
                let Some((stream_id, stream)) = active_stream.as_ref() else {
                    continue;
                };
                let live = stream.live();
                if live.revision == live_sent {
                    continue;
                }
                live_sent = live.revision;
                let resp = Response::StreamLive {
                    stream_id: *stream_id,
                    live,
                };
                if write_response(&mut writer, &resp, DEFAULT_MAX_FRAME_BYTES).is_err() {
                    break;
                }
                continue;
            }
            WorkerInput::Eof => break,
            WorkerInput::Error(err) => {
                let _ = write_response(
                    &mut writer,
                    &Response::Error(WireError::from_inflect(&err)),
                    DEFAULT_MAX_FRAME_BYTES,
                );
                break;
            }
        };

        if let Request::OwnVoice { model_path } = req {
            engine.set_own_voice(model_path.as_deref().map(Path::new));
            continue;
        }
        if let Request::KnownVoice { sound } = req {
            engine.set_known_voice(sound);
            continue;
        }
        let should_exit = matches!(req, Request::Shutdown);
        if matches!(req, Request::StreamBegin { .. }) {
            live_sent = 0;
        }
        let resp = handle_request(
            &mut engine,
            &mut active_stream,
            &mut pending_transcribe,
            &pass_cancel,
            req,
        );

        if write_response(&mut writer, &resp, DEFAULT_MAX_FRAME_BYTES).is_err() {
            break;
        }
        if should_exit {
            break;
        }
        if let Some(sound) = engine.learned_voice() {
            let learned = Response::LearnedVoice { sound };
            if write_response(&mut writer, &learned, DEFAULT_MAX_FRAME_BYTES).is_err() {
                break;
            }
        }
    }

    // Every answer is flushed as it is written. The threads of the speaker model may still be at
    // work, and nothing here waits for them.
    end_process(0)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn handle_request(
    engine: &mut NativeSttEngine,
    active_stream: &mut Option<(u64, Box<dyn SttStream>)>,
    pending_transcribe: &mut Option<(SttOptions, Vec<f32>)>,
    pass_cancel: &Mutex<PassCancel>,
    req: Request,
) -> Response {
    match req {
        Request::Load { model_path } => {
            *active_stream = None;
            *pending_transcribe = None;
            match engine.load(Path::new(&model_path)) {
                Ok(()) => match engine.loaded_info() {
                    Some(info) => Response::Loaded(info.clone()),
                    None => Response::Error(WireError::from_inflect(&InflectError::Stt(
                        "model metadata unavailable after load".to_owned(),
                    ))),
                },
                Err(err) => Response::Error(WireError::from_inflect(&err)),
            }
        }
        Request::WarmUp { model_path } => match engine.warm_up(Path::new(&model_path)) {
            Ok(()) => Response::WarmedUp,
            Err(err) => Response::Error(WireError::from_inflect(&err)),
        },
        Request::TranscribeBegin { opts } => {
            if !engine.is_loaded() {
                return Response::Error(WireError::from_inflect(&InflectError::NoModel));
            }
            if active_stream.is_some() {
                return Response::Error(WireError::from_inflect(&InflectError::Stt(
                    "cannot begin transcribe while a stream is active".to_owned(),
                )));
            }
            *pending_transcribe = Some((opts, Vec::new()));
            Response::Ack
        }
        Request::TranscribeChunk { samples } => match pending_transcribe.as_mut() {
            Some((_, buf)) => {
                buf.extend_from_slice(&samples);
                Response::Ack
            }
            None => Response::Error(WireError::from_inflect(&InflectError::Stt(
                "received TranscribeChunk without TranscribeBegin".to_owned(),
            ))),
        },
        Request::TranscribeFinish => match pending_transcribe.take() {
            Some((opts, buf)) => {
                let cancel = lock(pass_cancel).clone();
                let interrupted = || {
                    Response::Error(WireError {
                        kind: WireErrorKind::Interrupted,
                        message: "the pass was interrupted".to_owned(),
                    })
                };
                if cancel.is_cancelled() {
                    return interrupted();
                }
                match engine.transcribe_cancellable(&buf, &opts, &cancel) {
                    Ok(tx) => Response::Transcript(tx),
                    Err(_) if cancel.is_cancelled() => interrupted(),
                    Err(err) => Response::Error(WireError::from_inflect(&err)),
                }
            }
            None => Response::Error(WireError::from_inflect(&InflectError::Stt(
                "received TranscribeFinish without TranscribeBegin".to_owned(),
            ))),
        },
        Request::StreamBegin { stream_id, opts } => {
            if active_stream.is_some() {
                return Response::Error(WireError::from_inflect(&InflectError::Stt(
                    "stream already active".to_owned(),
                )));
            }
            match engine.start_stream(&opts) {
                Ok(stream) => {
                    *active_stream = Some((stream_id, stream));
                    Response::StreamBegun { stream_id }
                }
                Err(err) => Response::Error(WireError::from_inflect(&err)),
            }
        }
        Request::StreamFeed { stream_id, samples } => match active_stream.as_mut() {
            Some((id, stream)) if *id == stream_id => match stream.feed(&samples) {
                Ok(()) => Response::StreamAck { stream_id },
                Err(err) => {
                    *active_stream = None;
                    Response::Error(WireError::from_inflect(&err))
                }
            },
            _ => Response::Error(WireError::from_inflect(&InflectError::Stt(format!(
                "no active stream with id {stream_id}"
            )))),
        },
        Request::StreamNames { stream_id, names } => match active_stream.as_mut() {
            Some((id, stream)) if *id == stream_id => match stream.listen_for(&names) {
                Ok(()) => Response::StreamAck { stream_id },
                Err(err) => {
                    *active_stream = None;
                    Response::Error(WireError::from_inflect(&err))
                }
            },
            _ => Response::Error(WireError::from_inflect(&InflectError::Stt(format!(
                "no active stream with id {stream_id}"
            )))),
        },
        Request::StreamFinish { stream_id } => match active_stream.take() {
            Some((id, stream)) if id == stream_id => match stream.finish() {
                Ok(tx) => Response::Transcript(tx),
                Err(err) => Response::Error(WireError::from_inflect(&err)),
            },
            other => {
                *active_stream = other;
                Response::Error(WireError::from_inflect(&InflectError::Stt(format!(
                    "no active stream with id {stream_id}"
                ))))
            }
        },
        Request::StreamAbort { stream_id } => {
            if active_stream
                .as_ref()
                .is_some_and(|(id, _)| *id == stream_id)
            {
                *active_stream = None;
            }
            Response::Ack
        }
        Request::Shutdown => {
            *active_stream = None;
            *pending_transcribe = None;
            engine.unload();
            Response::Ack
        }
        // The reader thread handles it and never passes it on.
        Request::Interrupt => unreachable!("an interruption is read beside the requests"),
        Request::OwnVoice { .. } | Request::KnownVoice { .. } => {
            unreachable!("handled before, as they have no answer")
        }
    }
}
