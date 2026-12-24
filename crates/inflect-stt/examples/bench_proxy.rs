//! Repeatable proxy-only benchmark and batch-transcription runner for `inflect-stt`.
//!
//! Built with default features (no `native`), so this calling process never links or
//! initializes Metal. Measures:
//! - Helper start-to-ready (`load`) across fresh worker spawns
//! - End-of-audio-to-transcript latency for streaming (real-time or burst) and offline runs
//! - Resident memory (RSS) and physical footprint (`phys_footprint`) of BOTH the calling
//!   process and the helper process across baseline -> loaded -> steady -> unloaded
//! - Batch transcription over a list of WAV files for WER scoring

use inflect_core::{SAMPLE_RATE, SttEngine, SttOptions};
use inflect_stt::TranscribeCppEngine;
use serde::Serialize;
use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, Serialize)]
struct MemSnapshot {
    rss_mb: f64,
    phys_footprint_mb: f64,
    peak_phys_footprint_mb: f64,
    pageins: u64,
    diskio_read_mb: f64,
}

#[cfg(target_os = "macos")]
fn mem_for_pid(pid: i32) -> Option<MemSnapshot> {
    use std::mem::MaybeUninit;

    const MB: f64 = 1024.0 * 1024.0;
    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr() as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    let info = unsafe { info.assume_init() };
    Some(MemSnapshot {
        rss_mb: info.ri_resident_size as f64 / MB,
        phys_footprint_mb: info.ri_phys_footprint as f64 / MB,
        peak_phys_footprint_mb: info.ri_lifetime_max_phys_footprint as f64 / MB,
        pageins: info.ri_pageins,
        diskio_read_mb: info.ri_diskio_bytesread as f64 / MB,
    })
}

#[cfg(not(target_os = "macos"))]
fn mem_for_pid(_pid: i32) -> Option<MemSnapshot> {
    None
}

fn self_pid() -> i32 {
    std::process::id() as i32
}

fn pid_exists(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[derive(Serialize)]
struct Stats {
    n: usize,
    min_ms: f64,
    p50_ms: f64,
    p95_ms: f64,
    max_ms: f64,
}

fn summarize(samples: &[f64]) -> Stats {
    assert!(!samples.is_empty());
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    let p50 = if n % 2 == 1 {
        sorted[n / 2]
    } else {
        0.5 * (sorted[n / 2 - 1] + sorted[n / 2])
    };
    let p95_idx = ((n as f64) * 0.95).ceil() as usize;
    let p95 = sorted[p95_idx.saturating_sub(1).min(n - 1)];
    Stats {
        n,
        min_ms: sorted[0],
        p50_ms: p50,
        p95_ms: p95,
        max_ms: sorted[n - 1],
    }
}

fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let mut reader =
        hound::WavReader::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let spec = reader.spec();
    if spec.sample_rate != SAMPLE_RATE {
        return Err(format!("{}: expected 16 kHz", path.display()));
    }
    let ch = spec.channels as usize;
    let raw: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|s| s.map(|v| f32::from(v) / 32768.0))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?,
        other => return Err(format!("unsupported wav format {other:?}")),
    };
    if ch == 1 {
        Ok(raw)
    } else {
        Ok(raw
            .chunks_exact(ch)
            .map(|f| f.iter().sum::<f32>() / ch as f32)
            .collect())
    }
}

fn pad_silence(samples: &[f32], lead_ms: u32, trail_ms: u32) -> Vec<f32> {
    let lead = (SAMPLE_RATE as usize * lead_ms as usize) / 1000;
    let trail = (SAMPLE_RATE as usize * trail_ms as usize) / 1000;
    let mut out = Vec::with_capacity(lead + samples.len() + trail);
    out.resize(lead, 0.0);
    out.extend_from_slice(samples);
    out.resize(out.len() + trail, 0.0);
    out
}

fn stream_once(
    engine: &mut TranscribeCppEngine,
    samples: &[f32],
    opts: &SttOptions,
    realtime: bool,
    chunk_ms: u32,
) -> Result<(inflect_core::Transcript, f64, usize), String> {
    let mut stream = engine.start_stream(opts).map_err(|e| e.to_string())?;
    let chunk_samples = ((SAMPLE_RATE as usize) * (chunk_ms as usize)) / 1000;
    let t_start = Instant::now();
    let mut fed = 0usize;
    let mut partials = 0usize;
    let mut last_partial = String::new();

    for chunk in samples.chunks(chunk_samples.max(1)) {
        fed += chunk.len();
        if realtime {
            let target = Duration::from_secs_f64(fed as f64 / f64::from(SAMPLE_RATE));
            let elapsed = t_start.elapsed();
            if target > elapsed {
                thread::sleep(target - elapsed);
            }
        }
        stream.feed(chunk).map_err(|e| e.to_string())?;
        if let Some(p) = stream.live().shown
            && p != last_partial
        {
            partials += 1;
            last_partial = p;
        }
    }

    let t_rel = Instant::now();
    let tx = stream.finish().map_err(|e| e.to_string())?;
    let rel_ms = t_rel.elapsed().as_secs_f64() * 1000.0;
    Ok((tx, rel_ms, partials))
}

fn cmd_latency(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(
            "usage: bench_proxy latency <model> <wav> [--runs N] [--warmup N] [--realtime] \
             [--offline] [--language L] [--hint H] [--pad-ms M]"
                .to_owned(),
        );
    }
    let model = PathBuf::from(&args[0]);
    let wav = PathBuf::from(&args[1]);
    let mut runs = 10usize;
    let mut warmup = 1usize;
    let mut realtime = false;
    let mut offline = false;
    let mut language = Some("en".to_owned());
    let mut hints = Vec::new();
    let mut pad_ms = 0u32;

    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--runs" => {
                i += 1;
                runs = args[i].parse().map_err(|e| format!("runs: {e}"))?;
            }
            "--warmup" => {
                i += 1;
                warmup = args[i].parse().map_err(|e| format!("warmup: {e}"))?;
            }
            "--realtime" => realtime = true,
            "--offline" => offline = true,
            "--language" => {
                i += 1;
                language = Some(args[i].clone());
            }
            "--hint" => {
                i += 1;
                hints.push(args[i].clone());
            }
            "--pad-ms" => {
                i += 1;
                pad_ms = args[i].parse().map_err(|e| format!("pad-ms: {e}"))?;
            }
            other => return Err(format!("unknown flag {other}")),
        }
        i += 1;
    }

    let raw_samples = read_wav(&wav)?;
    let samples = if pad_ms > 0 {
        pad_silence(&raw_samples, pad_ms, pad_ms)
    } else {
        raw_samples
    };
    let audio_s = samples.len() as f64 / f64::from(SAMPLE_RATE);
    let opts = SttOptions {
        language,
        names: hints.clone(),
        hints,
        word_timings: false,
        without_slips: false,
        live_preview: false,
    };

    let mut engine = TranscribeCppEngine::new();
    let t_load = Instant::now();
    engine.load(&model).map_err(|e| e.to_string())?;
    let load_ms = t_load.elapsed().as_secs_f64() * 1000.0;
    let caps = engine.capabilities();

    for w in 0..warmup {
        let (tx, _, _) = if offline {
            let t = Instant::now();
            let tx = engine
                .transcribe(&samples, &opts)
                .map_err(|e| e.to_string())?;
            (tx, t.elapsed().as_secs_f64() * 1000.0, 0)
        } else {
            stream_once(&mut engine, &samples, &opts, realtime, 100)?
        };
        if tx.text.trim().is_empty() {
            return Err(format!("warmup {w} returned empty transcript"));
        }
    }

    let mut release_ms = Vec::with_capacity(runs);
    let mut infer_ms_list = Vec::with_capacity(runs);
    let mut partials_count = 0usize;
    let mut empty_count = 0usize;
    let mut diffs = 0usize;
    let mut first_text = String::new();

    for r in 0..runs {
        let (tx, rel_ms, partials) = if offline {
            let t = Instant::now();
            let tx = engine
                .transcribe(&samples, &opts)
                .map_err(|e| e.to_string())?;
            (tx, t.elapsed().as_secs_f64() * 1000.0, 0)
        } else {
            stream_once(&mut engine, &samples, &opts, realtime, 100)?
        };
        release_ms.push(rel_ms);
        infer_ms_list.push(f64::from(tx.infer_ms));
        if tx.text.trim().is_empty() {
            empty_count += 1;
        }
        if r == 0 {
            first_text = tx.text;
            partials_count = partials;
        } else if tx.text != first_text {
            diffs += 1;
        }
    }

    let worker_pid = engine.worker_pid();
    engine.unload();
    let worker_exited = worker_pid.map(|p| !pid_exists(p)).unwrap_or(true);

    let out = serde_json::json!({
        "model": model,
        "wav": wav,
        "audio_s": audio_s,
        "pad_ms": pad_ms,
        "realtime": realtime,
        "offline": offline,
        "load_ms": load_ms,
        "capabilities": caps,
        "release_to_transcript": summarize(&release_ms),
        "samples_ms": release_ms,
        "infer_ms": summarize(&infer_ms_list),
        "partials_count": partials_count,
        "empty_count": empty_count,
        "text_diffs": diffs,
        "worker_exited": worker_exited,
        "text": first_text,
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(())
}

fn cmd_lifecycle(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err("usage: bench_proxy lifecycle <model> <wav> [--cycles N]".to_owned());
    }
    let model = PathBuf::from(&args[0]);
    let wav = PathBuf::from(&args[1]);
    let mut cycles = 10usize;
    if args.len() >= 4 && args[2] == "--cycles" {
        cycles = args[3].parse().map_err(|e| format!("cycles: {e}"))?;
    }

    let samples = read_wav(&wav)?;
    let opts = SttOptions {
        language: Some("en".to_owned()),
        hints: Vec::new(),
        names: Vec::new(),
        word_timings: false,
        without_slips: false,
        live_preview: false,
    };

    let caller_baseline = mem_for_pid(self_pid());

    // 1 excluded warmup cycle (ensures warm OS file cache and Metal shader cache).
    let mut engine = TranscribeCppEngine::new();
    let t_warm = Instant::now();
    engine.warm_up(&model).map_err(|e| e.to_string())?;
    let warm_up_ms = t_warm.elapsed().as_secs_f64() * 1000.0;

    engine.load(&model).map_err(|e| e.to_string())?;
    let _ = stream_once(&mut engine, &samples, &opts, false, 100)?;
    engine.unload();

    let mut start_to_ready_ms = Vec::with_capacity(cycles);
    let mut first_release_ms = Vec::with_capacity(cycles);
    let mut all_workers_exited = true;

    let mut caller_while_alive = None;
    let mut caller_after_exit = None;
    let mut worker_after_load = None;
    let mut worker_after_infer = None;
    let mut last_worker_pid = None;

    for idx in 0..cycles {
        let t0 = Instant::now();
        engine.load(&model).map_err(|e| e.to_string())?;
        let ready_ms = t0.elapsed().as_secs_f64() * 1000.0;
        start_to_ready_ms.push(ready_ms);

        let wpid = engine.worker_pid().ok_or("missing worker pid after load")?;
        if idx == cycles - 1 {
            worker_after_load = mem_for_pid(wpid as i32);
        }

        let (tx, rel_ms, _) = stream_once(&mut engine, &samples, &opts, false, 100)?;
        if tx.text.trim().is_empty() {
            return Err(format!("cycle {idx} produced empty transcript"));
        }
        first_release_ms.push(rel_ms);

        if idx == cycles - 1 {
            worker_after_infer = mem_for_pid(wpid as i32);
            caller_while_alive = mem_for_pid(self_pid());
            last_worker_pid = Some(wpid);
        }

        engine.unload();
        if pid_exists(wpid) {
            all_workers_exited = false;
        }
        if idx == cycles - 1 {
            caller_after_exit = mem_for_pid(self_pid());
        }
    }

    let out = serde_json::json!({
        "model": model,
        "wav": wav,
        "warm_up_ms": warm_up_ms,
        "helper_start_to_ready": summarize(&start_to_ready_ms),
        "start_to_ready_samples_ms": start_to_ready_ms,
        "fresh_worker_first_infer": summarize(&first_release_ms),
        "all_workers_exited": all_workers_exited,
        "last_worker_pid": last_worker_pid,
        "last_worker_still_exists": last_worker_pid.map(pid_exists),
        "memory": {
            "caller_baseline": caller_baseline,
            "caller_while_worker_alive": caller_while_alive,
            "caller_after_worker_exit": caller_after_exit,
            "worker_after_load": worker_after_load,
            "worker_after_infer": worker_after_infer,
        }
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
    Ok(())
}

fn cmd_batch(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(
            "usage: bench_proxy batch <model> [--language L] [--hint H]... [--stream] [--realtime] [--list FILE] <wav>..."
                .to_owned(),
        );
    }
    let model = PathBuf::from(&args[0]);
    let mut language = Some("en".to_owned());
    let mut hints = Vec::new();
    let mut use_stream = false;
    let mut realtime = false;
    let mut wavs = Vec::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--language" => {
                i += 1;
                language = Some(args[i].clone());
            }
            "--hint" => {
                i += 1;
                hints.push(args[i].clone());
            }
            "--stream" => use_stream = true,
            "--realtime" => {
                use_stream = true;
                realtime = true;
            }
            "--list" => {
                i += 1;
                let list = std::fs::read_to_string(&args[i]).map_err(|e| e.to_string())?;
                wavs.extend(list.lines().map(PathBuf::from));
            }
            other if other.starts_with("--") => return Err(format!("unknown flag {other}")),
            path => wavs.push(PathBuf::from(path)),
        }
        i += 1;
    }

    let opts = SttOptions {
        language,
        names: hints.clone(),
        hints,
        word_timings: false,
        without_slips: false,
        live_preview: false,
    };
    let mut engine = TranscribeCppEngine::new();
    engine.load(&model).map_err(|e| e.to_string())?;

    for wav in wavs {
        let samples = read_wav(&wav)?;
        let audio_s = samples.len() as f64 / f64::from(SAMPLE_RATE);
        let t = Instant::now();
        let heard = if use_stream {
            stream_once(&mut engine, &samples, &opts, realtime, 100)
        } else {
            engine
                .transcribe(&samples, &opts)
                .map(|tx| (tx, t.elapsed().as_secs_f64() * 1000.0, 0))
                .map_err(|e| e.to_string())
        };
        let (tx, wall_ms, partials) = match heard {
            Ok(heard) => heard,
            Err(error) => {
                println!("{}", serde_json::json!({ "wav": wav, "error": error }));
                continue;
            }
        };
        let row = serde_json::json!({
            "wav": wav,
            "audio_s": audio_s,
            "wall_ms": wall_ms,
            "infer_ms": tx.infer_ms,
            "partials": partials,
            "text": tx.text,
            "language": tx.language,
        });
        println!("{}", serde_json::to_string(&row).unwrap());
    }

    engine.unload();
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("usage: bench_proxy <latency|lifecycle|batch> ...");
        std::process::exit(1);
    }
    let res = match args[0].as_str() {
        "latency" => cmd_latency(&args[1..]),
        "lifecycle" => cmd_lifecycle(&args[1..]),
        "batch" => cmd_batch(&args[1..]),
        other => Err(format!("unknown subcommand: {other}")),
    };
    if let Err(err) = res {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}
