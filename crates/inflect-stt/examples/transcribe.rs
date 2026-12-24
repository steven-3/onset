use inflect_core::{SAMPLE_RATE, SttEngine, SttOptions};
use inflect_stt::TranscribeCppEngine;
use std::env;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

struct Args {
    model: PathBuf,
    wav: PathBuf,
    in_process: bool,
    realtime: bool,
    warm_up: bool,
    word_timings: bool,
    offline: bool,
    json: bool,
    chunk_ms: u32,
    language: Option<String>,
    hints: Vec<String>,
}

fn parse_args() -> Result<Args, String> {
    let mut raw = env::args().skip(1);
    let mut positional = Vec::new();
    let mut in_process = false;
    let mut realtime = true;
    let mut warm_up = false;
    let mut word_timings = false;
    let mut offline = false;
    let mut json = false;
    let mut chunk_ms = 100u32;
    let mut language = None;
    let mut hints = Vec::new();

    while let Some(arg) = raw.next() {
        match arg.as_str() {
            "--in-process" => in_process = true,
            "--no-realtime" => realtime = false,
            "--warm-up" => warm_up = true,
            "--word-timings" => word_timings = true,
            "--offline" => offline = true,
            "--json" => json = true,
            "--chunk-ms" => {
                let val = raw.next().ok_or("--chunk-ms requires a value")?;
                chunk_ms = val
                    .parse()
                    .map_err(|e| format!("invalid --chunk-ms {val:?}: {e}"))?;
            }
            "--language" => {
                let val = raw.next().ok_or("--language requires a value")?;
                language = Some(val);
            }
            "--hint" => {
                let val = raw.next().ok_or("--hint requires a value")?;
                hints.push(val);
            }
            "-h" | "--help" => {
                return Err(
                    "usage: transcribe <model> <wav> [--in-process] [--no-realtime] [--offline] \
                     [--warm-up] [--language <code>] [--hint <term>]... [--word-timings] \
                     [--chunk-ms <ms>] [--json]"
                        .to_owned(),
                );
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown flag: {other}"));
            }
            _ => positional.push(arg),
        }
    }

    if positional.len() != 2 {
        return Err("expected <model> <wav> arguments (run with --help for options)".to_owned());
    }

    Ok(Args {
        model: PathBuf::from(&positional[0]),
        wav: PathBuf::from(&positional[1]),
        in_process,
        realtime,
        warm_up,
        word_timings,
        offline,
        json,
        chunk_ms: chunk_ms.max(20),
        language,
        hints,
    })
}

fn read_wav_16k_mono(path: &Path) -> Result<Vec<f32>, String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let spec = reader.spec();
    if spec.sample_rate != SAMPLE_RATE {
        return Err(format!(
            "{}: expected {} Hz WAV, got {} Hz",
            path.display(),
            SAMPLE_RATE,
            spec.sample_rate
        ));
    }
    let channels = spec.channels as usize;
    if channels == 0 {
        return Err(format!("{}: WAV has 0 channels", path.display()));
    }

    let raw: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|s| s.map(|v| f32::from(v) / 32768.0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading i16 samples: {e}"))?,
        (hound::SampleFormat::Int, 24) => reader
            .samples::<i32>()
            .map(|s| s.map(|v| v as f32 / 8_388_608.0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading i24 samples: {e}"))?,
        (hound::SampleFormat::Int, 32) => reader
            .samples::<i32>()
            .map(|s| s.map(|v| v as f32 / 2_147_483_648.0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading i32 samples: {e}"))?,
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("failed reading f32 samples: {e}"))?,
        (fmt, bits) => {
            return Err(format!(
                "{}: unsupported WAV format {fmt:?} {bits}-bit",
                path.display()
            ));
        }
    };

    if channels == 1 {
        Ok(raw)
    } else {
        Ok(raw
            .chunks_exact(channels)
            .map(|frame| frame.iter().sum::<f32>() / channels as f32)
            .collect())
    }
}

fn build_engine(in_process: bool) -> Result<TranscribeCppEngine, String> {
    if !in_process {
        return Ok(TranscribeCppEngine::new());
    }
    #[cfg(feature = "native")]
    {
        Ok(TranscribeCppEngine::in_process())
    }
    #[cfg(not(feature = "native"))]
    {
        Err("--in-process requires building inflect-stt with `--features native`".to_owned())
    }
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let samples = read_wav_16k_mono(&args.wav)?;
    let audio_s = samples.len() as f64 / f64::from(SAMPLE_RATE);

    let mut engine = build_engine(args.in_process)?;

    let warm_up_ms = if args.warm_up {
        let t = Instant::now();
        engine
            .warm_up(&args.model)
            .map_err(|e| format!("warm_up failed: {e}"))?;
        Some(t.elapsed().as_secs_f64() * 1000.0)
    } else {
        None
    };

    let t_load = Instant::now();
    engine
        .load(&args.model)
        .map_err(|e| format!("load failed: {e}"))?;
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    let caps = engine.capabilities();

    let opts = SttOptions {
        language: args.language.clone(),
        hints: args.hints.clone(),
        names: args.hints.clone(),
        word_timings: args.word_timings,
        ..SttOptions::default()
    };

    let mut partials: Vec<String> = Vec::new();
    let (transcript, release_to_transcript_ms) = if args.offline {
        let t = Instant::now();
        let tx = engine
            .transcribe(&samples, &opts)
            .map_err(|e| format!("transcribe failed: {e}"))?;
        (tx, t.elapsed().as_secs_f64() * 1000.0)
    } else {
        let mut stream = engine
            .start_stream(&opts)
            .map_err(|e| format!("start_stream failed: {e}"))?;
        let chunk_samples = ((SAMPLE_RATE as usize) * (args.chunk_ms as usize)) / 1000;
        let stream_start = Instant::now();
        let mut fed_samples = 0usize;
        let mut last_partial = String::new();

        for chunk in samples.chunks(chunk_samples.max(1)) {
            fed_samples += chunk.len();
            if args.realtime {
                let target = Duration::from_secs_f64(fed_samples as f64 / f64::from(SAMPLE_RATE));
                let elapsed = stream_start.elapsed();
                if target > elapsed {
                    thread::sleep(target - elapsed);
                }
            }
            stream
                .feed(chunk)
                .map_err(|e| format!("stream feed failed: {e}"))?;
            if let Some(p) = stream.live().shown
                && p != last_partial
            {
                if !args.json {
                    eprintln!("[partial] {p}");
                }
                last_partial = p.clone();
                partials.push(p);
            }
        }

        let t_release = Instant::now();
        let tx = stream
            .finish()
            .map_err(|e| format!("stream finish failed: {e}"))?;
        let release_ms = t_release.elapsed().as_secs_f64() * 1000.0;
        (tx, release_ms)
    };

    engine.unload();

    if args.json {
        let report = serde_json::json!({
            "mode": if args.in_process { "in_process" } else { "proxy" },
            "realtime": args.realtime,
            "offline": args.offline,
            "model": args.model,
            "wav": args.wav,
            "audio_s": audio_s,
            "warm_up_ms": warm_up_ms,
            "load_ms": load_ms,
            "release_to_transcript_ms": release_to_transcript_ms,
            "infer_ms": transcript.infer_ms,
            "capabilities": caps,
            "partials_count": partials.len(),
            "text": transcript.text,
            "segments_count": transcript.segments.len(),
            "language": transcript.language,
        });
        println!("{}", serde_json::to_string_pretty(&report).unwrap());
    } else {
        println!(
            "mode:       {}",
            if args.in_process {
                "in-process"
            } else {
                "proxy"
            }
        );
        if let Some(w) = warm_up_ms {
            println!("warm_up:    {w:.1} ms");
        }
        println!("load:       {load_ms:.1} ms");
        println!("audio:      {audio_s:.2} s");
        println!(
            "caps:       vocab={} word_timings={} streaming={}",
            caps.vocabulary_hints, caps.word_timings, caps.streaming
        );
        println!(
            "end->text:  {release_to_transcript_ms:.1} ms (infer_ms={})",
            transcript.infer_ms
        );
        println!("text:       {}", transcript.text);
    }

    Ok(())
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
