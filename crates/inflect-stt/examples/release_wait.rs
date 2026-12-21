//! Times release to final transcript through the real helper, alternating two warm helper
//! builds, so the wait a preview in flight adds at release can be compared against a baseline.
//! It speaks the helper protocol itself, so a burst reaches the helper as one feed frame.
//!
//! ```text
//! release_wait cuts --model PATH --side NAME=WORKER... --mode burst|paced --wav PATH \
//!     --from-ms N --to-ms N [--cuts 24] [--live-preview] [--gate COMMAND]
//! release_wait long --model PATH --side NAME=WORKER... --wav PATH --seconds 300 [--live-preview]
//! ```
//!
//! `cuts` prints one JSON line per release. `burst` sends everything before the cut in one feed,
//! so nothing commits, then waits 5 to 8 ms after the acknowledgement and times the last 15 ms
//! feed through to the transcript. `paced` feeds the same audio at speaking pace, stops feeding
//! for 500 ms so a preview is due, sends the last 300 ms in one feed so one starts on it, then
//! waits and times the release the same way.
//!
//! `--gate` runs a shell command before each cut and waits for it, for example one that waits
//! until nothing else is using the GPU, then makes one untimed release to wake the GPU.
//!
//! `long` feeds the WAV, repeated, at speaking pace for the given time and prints the helper's
//! peak memory before and after.

use inflect_core::{SAMPLE_RATE, SttOptions};
use inflect_stt::framing::DEFAULT_MAX_FRAME_BYTES;
use inflect_stt::protocol::{Request, Response, read_response, write_request, write_stream_feed};
use serde_json::json;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PIECE_MS: usize = 20;
const LAST_FEED_MS: usize = 15;
const PACED_BURST_MS: usize = 300;
/// Long enough that a preview run during the pause is followed by its 400 ms interval, so the
/// one the last feed makes due starts at once.
const PACED_PAUSE: Duration = Duration::from_millis(1000);

fn samples(ms: usize) -> usize {
    SAMPLE_RATE as usize * ms / 1000
}

fn read_wav(path: &Path) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).expect("open wav");
    let spec = reader.spec();
    assert_eq!(spec.sample_rate, SAMPLE_RATE, "expected 16 kHz");
    assert_eq!(spec.channels, 1, "expected mono");
    reader
        .samples::<i16>()
        .map(|s| f32::from(s.expect("sample")) / 32768.0)
        .collect()
}

#[cfg(target_os = "macos")]
fn peak_footprint_mb(pid: u32) -> Option<f64> {
    use std::mem::MaybeUninit;
    let mut info = MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: proc_pid_rusage fills the struct it is given for a live pid.
    let rc = unsafe {
        libc::proc_pid_rusage(
            pid as i32,
            libc::RUSAGE_INFO_V4,
            info.as_mut_ptr() as *mut libc::rusage_info_t,
        )
    };
    if rc != 0 {
        return None;
    }
    // SAFETY: rc == 0 means the struct was written.
    let info = unsafe { info.assume_init() };
    Some(info.ri_lifetime_max_phys_footprint as f64 / (1024.0 * 1024.0))
}

#[cfg(not(target_os = "macos"))]
fn peak_footprint_mb(_pid: u32) -> Option<f64> {
    None
}

#[cfg(unix)]
fn load1() -> f64 {
    let mut loads = [0f64; 3];
    // SAFETY: getloadavg writes at most the given count into the array.
    let n = unsafe { libc::getloadavg(loads.as_mut_ptr(), 3) };
    if n < 1 { f64::NAN } else { loads[0] }
}

#[cfg(not(unix))]
fn load1() -> f64 {
    f64::NAN
}

/// One warm helper process.
struct Side {
    name: String,
    child: Child,
    tx: BufWriter<ChildStdin>,
    rx: BufReader<ChildStdout>,
    next_stream: u64,
}

impl Side {
    fn spawn(name: &str, worker: &Path, model: &Path) -> Self {
        let mut child = Command::new(worker)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn helper");
        let tx = BufWriter::new(child.stdin.take().expect("stdin"));
        let rx = BufReader::new(child.stdout.take().expect("stdout"));
        let mut side = Self {
            name: name.to_owned(),
            child,
            tx,
            rx,
            next_stream: 1,
        };
        side.send(&Request::Load {
            model_path: model.display().to_string(),
        });
        match side.reply() {
            Response::Loaded(_) => side,
            other => panic!("load: {other:?}"),
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }

    fn send(&mut self, request: &Request) {
        write_request(&mut self.tx, request, DEFAULT_MAX_FRAME_BYTES).expect("write request");
        self.tx.flush().expect("flush");
    }

    /// The next reply, skipping the live text the helper pushes between replies.
    fn reply(&mut self) -> Response {
        loop {
            match read_response(&mut self.rx, DEFAULT_MAX_FRAME_BYTES)
                .expect("read response")
                .expect("helper closed its output")
            {
                Response::StreamLive { .. } => continue,
                Response::Error(err) => panic!("helper error: {err:?}"),
                other => return other,
            }
        }
    }

    fn begin(&mut self, opts: &SttOptions) -> u64 {
        let stream_id = self.next_stream;
        self.next_stream += 1;
        self.send(&Request::StreamBegin {
            stream_id,
            opts: opts.clone(),
        });
        match self.reply() {
            Response::StreamBegun { .. } => stream_id,
            other => panic!("begin: {other:?}"),
        }
    }

    /// One feed frame, however long, answered by one acknowledgement.
    fn feed(&mut self, stream_id: u64, samples: &[f32]) {
        write_stream_feed(&mut self.tx, stream_id, samples, DEFAULT_MAX_FRAME_BYTES)
            .expect("write feed");
        self.tx.flush().expect("flush");
        match self.reply() {
            Response::StreamAck { .. } => {}
            other => panic!("feed: {other:?}"),
        }
    }

    fn finish(&mut self, stream_id: u64) -> String {
        self.send(&Request::StreamFinish { stream_id });
        match self.reply() {
            Response::Transcript(transcript) => transcript.text,
            other => panic!("finish: {other:?}"),
        }
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = write_request(&mut self.tx, &Request::Shutdown, DEFAULT_MAX_FRAME_BYTES);
        let _ = self.tx.flush();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Args {
    command: String,
    model: PathBuf,
    sides: Vec<(String, PathBuf)>,
    mode: String,
    wav: PathBuf,
    from_ms: usize,
    to_ms: usize,
    cuts: usize,
    seconds: usize,
    live_preview: bool,
    gate: Option<String>,
}

fn parse_args() -> Args {
    let mut it = std::env::args().skip(1);
    let command = it.next().expect("command: cuts | long");
    let mut args = Args {
        command,
        model: PathBuf::new(),
        sides: Vec::new(),
        mode: "burst".to_owned(),
        wav: PathBuf::new(),
        from_ms: 0,
        to_ms: 0,
        cuts: 24,
        seconds: 300,
        live_preview: false,
        gate: None,
    };
    while let Some(flag) = it.next() {
        let mut value = || it.next().unwrap_or_else(|| panic!("{flag} needs a value"));
        match flag.as_str() {
            "--model" => args.model = value().into(),
            "--side" => {
                let v = value();
                let (name, path) = v.split_once('=').expect("--side NAME=WORKER");
                args.sides.push((name.to_owned(), path.into()));
            }
            "--mode" => args.mode = value(),
            "--wav" => args.wav = value().into(),
            "--from-ms" => args.from_ms = value().parse().expect("--from-ms"),
            "--to-ms" => args.to_ms = value().parse().expect("--to-ms"),
            "--cuts" => args.cuts = value().parse().expect("--cuts"),
            "--seconds" => args.seconds = value().parse().expect("--seconds"),
            "--live-preview" => args.live_preview = true,
            "--gate" => args.gate = Some(value()),
            other => panic!("unknown flag {other}"),
        }
    }
    assert!(!args.sides.is_empty(), "at least one --side");
    args
}

fn feed_paced(side: &mut Side, stream_id: u64, audio: &[f32], started: Instant) {
    for (i, piece) in audio.chunks(samples(PIECE_MS)).enumerate() {
        let due = started + Duration::from_millis((i * PIECE_MS) as u64);
        if let Some(wait) = due.checked_duration_since(Instant::now()) {
            thread::sleep(wait);
        }
        side.feed(stream_id, piece);
    }
}

/// One release at `cut` samples. Returns the release time in ms and the transcript.
fn release(
    side: &mut Side,
    opts: &SttOptions,
    mode: &str,
    audio: &[f32],
    cut: usize,
    settle_ms: u64,
) -> (f64, String) {
    let last = cut - samples(LAST_FEED_MS);
    let id = side.begin(opts);
    match mode {
        "burst" => side.feed(id, &audio[..last]),
        "paced" => {
            let burst_from = cut - samples(PACED_BURST_MS);
            feed_paced(side, id, &audio[..burst_from], Instant::now());
            thread::sleep(PACED_PAUSE);
            side.feed(id, &audio[burst_from..last]);
        }
        other => panic!("unknown mode {other}"),
    }
    thread::sleep(Duration::from_millis(settle_ms));
    let t0 = Instant::now();
    side.feed(id, &audio[last..cut]);
    let text = side.finish(id);
    (t0.elapsed().as_secs_f64() * 1000.0, text)
}

fn open_sides(args: &Args) -> Vec<Side> {
    args.sides
        .iter()
        .map(|(name, worker)| Side::spawn(name, worker, &args.model))
        .collect()
}

fn run_cuts(args: &Args) {
    let audio = read_wav(&args.wav);
    let opts = SttOptions {
        live_preview: args.live_preview,
        ..SttOptions::default()
    };
    let mut sides = open_sides(args);
    let at = |i: usize| -> usize {
        let span = args.to_ms - args.from_ms;
        let ms = args.from_ms as f64 + span as f64 * i as f64 / (args.cuts.max(2) - 1) as f64;
        samples(ms.round() as usize).min(audio.len())
    };
    // Warm every side twice on the first cut before timing anything.
    for _ in 0..2 {
        for side in sides.iter_mut() {
            let _ = release(side, &opts, &args.mode, &audio, at(0), 6);
        }
    }
    for i in 0..args.cuts {
        let cut = at(i);
        let settle_ms = 5 + (i % 4) as u64;
        let order: Vec<usize> = if i % 2 == 0 {
            (0..sides.len()).collect()
        } else {
            (0..sides.len()).rev().collect()
        };
        if let Some(gate) = &args.gate {
            let _ = Command::new("/bin/sh").arg("-c").arg(gate).status();
            // The GPU slows down while idle, and the gate leaves it idle: one release before
            // the timed ones, so the first side does not pay for waking it. A paced cut feeds
            // seconds of speech first, which wakes it anyway.
            if args.mode == "burst" {
                let _ = release(
                    &mut sides[order[0]],
                    &opts,
                    &args.mode,
                    &audio,
                    cut,
                    settle_ms,
                );
            }
        }
        for s in order {
            let side = &mut sides[s];
            let load = load1();
            let (ms, text) = release(side, &opts, &args.mode, &audio, cut, settle_ms);
            println!(
                "{}",
                json!({
                    "side": side.name,
                    "mode": args.mode,
                    "cut_ms": cut as f64 * 1000.0 / SAMPLE_RATE as f64,
                    "release_ms": ms,
                    "load1": load,
                    "text": text,
                })
            );
        }
    }
}

fn run_long(args: &Args) {
    let clip = read_wav(&args.wav);
    let total = samples(args.seconds * 1000);
    let audio: Vec<f32> = clip.iter().copied().cycle().take(total).collect();
    let opts = SttOptions {
        live_preview: args.live_preview,
        ..SttOptions::default()
    };
    let mut sides = open_sides(args);
    for side in sides.iter_mut() {
        let pid = side.pid();
        let before = peak_footprint_mb(pid);
        let load_before = load1();
        let id = side.begin(&opts);
        feed_paced(side, id, &audio, Instant::now());
        let t0 = Instant::now();
        let text = side.finish(id);
        let release_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let after = peak_footprint_mb(pid);
        println!(
            "{}",
            json!({
                "side": side.name,
                "seconds": args.seconds,
                "peak_mb_after_load": before,
                "peak_mb_after_dictation": after,
                "release_ms": release_ms,
                "words": text.split_whitespace().count(),
                "load1_before": load_before,
                "load1_after": load1(),
            })
        );
    }
}

fn main() {
    let args = parse_args();
    match args.command.as_str() {
        "cuts" => run_cuts(&args),
        "long" => run_long(&args),
        other => panic!("unknown command {other}"),
    }
}
