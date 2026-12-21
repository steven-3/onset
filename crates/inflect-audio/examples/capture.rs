use inflect_audio::{MicAudioSource, VoiceActivityDetector, WavAudioSource, write_wav_16k_mono};
use inflect_core::{AudioSource, InflectError, PermissionKind, SAMPLE_RATE, WarmPolicy};
use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

struct Args {
    seconds: f64,
    out: Option<PathBuf>,
    device: Option<String>,
    preroll_ms: u32,
    wav_input: Option<PathBuf>,
    list_devices: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args {
        seconds: 3.0,
        out: None,
        device: None,
        preroll_ms: 0,
        wav_input: None,
        list_devices: false,
    };

    let mut it = env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--seconds" => {
                let raw = it
                    .next()
                    .ok_or_else(|| "--seconds requires a number".to_owned())?;
                args.seconds = raw
                    .parse::<f64>()
                    .map_err(|_| format!("invalid --seconds value: {raw}"))?;
                if !args.seconds.is_finite() || args.seconds <= 0.0 {
                    return Err("--seconds must be positive".to_owned());
                }
            }
            "--out" => {
                let raw = it
                    .next()
                    .ok_or_else(|| "--out requires a file path".to_owned())?;
                args.out = Some(PathBuf::from(raw));
            }
            "--device" => {
                let raw = it
                    .next()
                    .ok_or_else(|| "--device requires a name or id".to_owned())?;
                args.device = Some(raw);
            }
            "--preroll-ms" => {
                let raw = it
                    .next()
                    .ok_or_else(|| "--preroll-ms requires milliseconds".to_owned())?;
                args.preroll_ms = raw
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --preroll-ms value: {raw}"))?;
            }
            "--wav" => {
                let raw = it
                    .next()
                    .ok_or_else(|| "--wav requires an input wav path".to_owned())?;
                args.wav_input = Some(PathBuf::from(raw));
            }
            "--list-devices" => {
                args.list_devices = true;
            }
            "--help" | "-h" => {
                println!(
                    "Usage: capture --seconds <SECS> --out <PATH> [--device <NAME>] [--preroll-ms <MS>] [--wav <INPUT.WAV>] [--list-devices]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if !args.list_devices && args.out.is_none() {
        return Err("--out <PATH> is required".to_owned());
    }
    Ok(args)
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(parsed) => parsed,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    if args.list_devices {
        let mic = MicAudioSource::new();
        match mic.list_devices() {
            Ok(devices) => {
                println!("input devices: {}", devices.len());
                for dev in devices {
                    let marker = if dev.is_default { " (default)" } else { "" };
                    println!("  - {} [{}]{marker}", dev.name, dev.id);
                }
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("error listing devices: {err}");
                return ExitCode::FAILURE;
            }
        }
    }

    let out_path = args.out.expect("validated --out");
    let result = if let Some(wav_path) = args.wav_input {
        println!(
            "source: WavAudioSource (realtime) from {}",
            wav_path.display()
        );
        let mut source = WavAudioSource::realtime(wav_path);
        run_capture(&mut source, None, args.seconds, &out_path)
    } else {
        let mut mic = MicAudioSource::with_warm_policy(WarmPolicy {
            unload_after_idle_secs: None,
            preroll_ms: args.preroll_ms,
        });
        match mic.list_devices() {
            Ok(devices) => {
                println!("input devices detected: {}", devices.len());
                for dev in &devices {
                    let marker = if dev.is_default { " (default)" } else { "" };
                    println!("  - {} [{}]{marker}", dev.name, dev.id);
                }
            }
            Err(err) => eprintln!("warning: could not list devices: {err}"),
        }

        if args.preroll_ms > 0 {
            if let Err(err) = mic.arm(args.device.as_deref()) {
                report_mic_error(&err);
                return ExitCode::FAILURE;
            }
            let wait = Duration::from_millis(u64::from(args.preroll_ms) + 100);
            println!(
                "armed preroll ({} ms), waiting {} ms...",
                args.preroll_ms,
                wait.as_millis()
            );
            thread::sleep(wait);
        }

        let res = run_capture(&mut mic, args.device.as_deref(), args.seconds, &out_path);
        mic.disarm();
        res
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            report_mic_error(&err);
            ExitCode::FAILURE
        }
    }
}

fn run_capture(
    source: &mut dyn AudioSource,
    device: Option<&str>,
    seconds: f64,
    out_path: &Path,
) -> inflect_core::Result<()> {
    let start_begin = Instant::now();
    source.start(device)?;
    let start_call_ms = start_begin.elapsed().as_secs_f64() * 1_000.0;

    let target = Duration::from_secs_f64(seconds);
    let mut captured = Vec::with_capacity((seconds * f64::from(SAMPLE_RATE)) as usize + 4_096);
    let mut first_sample_ms: Option<f64> = None;
    let mut max_rms = 0.0f32;
    let mut max_peak = 0.0f32;

    while start_begin.elapsed() < target {
        let n = source.drain(&mut captured)?;
        if n > 0 && first_sample_ms.is_none() {
            first_sample_ms = Some(start_begin.elapsed().as_secs_f64() * 1_000.0);
        }
        let level = source.level();
        max_rms = max_rms.max(level.rms);
        max_peak = max_peak.max(level.peak);
        thread::sleep(Duration::from_millis(2));
    }

    let remainder = source.stop()?;
    if !remainder.is_empty() && first_sample_ms.is_none() {
        first_sample_ms = Some(start_begin.elapsed().as_secs_f64() * 1_000.0);
    }
    captured.extend_from_slice(&remainder);

    write_wav_16k_mono(out_path, &captured)?;

    let vad = VoiceActivityDetector::new();
    let trimmed = vad.trim_silence(&captured);
    let pauses = vad.find_pause_boundaries(&captured);
    let duration_s = captured.len() as f64 / f64::from(SAMPLE_RATE);
    let speech_s = trimmed.len() as f64 / f64::from(SAMPLE_RATE);

    println!("start_call_ms: {start_call_ms:.3}");
    match first_sample_ms {
        Some(ms) => println!("first_sample_latency_ms: {ms:.3}"),
        None => println!("first_sample_latency_ms: none (0 samples received)"),
    }
    println!(
        "captured: {} samples ({duration_s:.3} s at {SAMPLE_RATE} Hz mono)",
        captured.len()
    );
    println!("levels: max_rms={max_rms:.4} max_peak={max_peak:.4}");
    println!(
        "vad: speech_duration={speech_s:.3} s pauses={}",
        pauses.len()
    );
    println!("wrote: {}", out_path.display());
    Ok(())
}

fn report_mic_error(err: &InflectError) {
    eprintln!("capture failed: {err}");
    if matches!(err, InflectError::Permission(PermissionKind::Microphone)) {
        eprintln!(
            "hint: grant Microphone permission in System Settings -> Privacy & Security -> Microphone to the terminal or host app running this binary."
        );
    }
}
