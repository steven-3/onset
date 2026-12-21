use inflect_audio::{
    LevelMeter, MicAudioSource, PushedAudioSource, StreamingResampler, VoiceActivityDetector,
    spsc_ring,
};
use inflect_core::{AudioLevel, AudioSource, SAMPLE_RATE, WarmPolicy};
use std::f32::consts::PI;
use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
#[repr(C)]
struct Timeval {
    tv_sec: i64,
    tv_usec: i32,
}

#[cfg(unix)]
#[repr(C)]
struct Rusage {
    ru_utime: Timeval,
    ru_stime: Timeval,
    _rest: [i64; 14],
}

#[cfg(unix)]
unsafe extern "C" {
    fn getrusage(who: i32, usage: *mut Rusage) -> i32;
}

#[derive(Clone, Copy, Default)]
struct CpuTime {
    user_s: f64,
    sys_s: f64,
}

impl CpuTime {
    fn total(self) -> f64 {
        self.user_s + self.sys_s
    }

    fn delta(self, earlier: Self) -> Self {
        Self {
            user_s: (self.user_s - earlier.user_s).max(0.0),
            sys_s: (self.sys_s - earlier.sys_s).max(0.0),
        }
    }
}

#[cfg(unix)]
fn process_cpu_time() -> CpuTime {
    const RUSAGE_SELF: i32 = 0;
    let mut usage = std::mem::MaybeUninit::<Rusage>::zeroed();
    let rc = unsafe { getrusage(RUSAGE_SELF, usage.as_mut_ptr()) };
    if rc != 0 {
        return CpuTime::default();
    }
    let u = unsafe { usage.assume_init() };
    CpuTime {
        user_s: u.ru_utime.tv_sec as f64 + f64::from(u.ru_utime.tv_usec) * 1e-6,
        sys_s: u.ru_stime.tv_sec as f64 + f64::from(u.ru_stime.tv_usec) * 1e-6,
    }
}

#[cfg(not(unix))]
fn process_cpu_time() -> CpuTime {
    CpuTime::default()
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct MachTimeValue {
    seconds: i32,
    microseconds: i32,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct ThreadBasicInfo {
    user_time: MachTimeValue,
    system_time: MachTimeValue,
    cpu_usage: i32,
    policy: i32,
    run_state: i32,
    flags: i32,
    suspend_count: i32,
    sleep_time: i32,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn mach_task_self() -> u32;
    fn task_threads(target_task: u32, act_list: *mut *mut u32, act_list_cnt: *mut u32) -> i32;
    fn thread_info(
        target_act: u32,
        flavor: i32,
        thread_info_out: *mut i32,
        thread_info_out_cnt: *mut u32,
    ) -> i32;
    fn mach_port_deallocate(task: u32, name: u32) -> i32;
    fn vm_deallocate(target_task: u32, address: usize, size: usize) -> i32;
}

#[cfg(target_os = "macos")]
fn snapshot_threads() -> Vec<(u32, u64)> {
    const THREAD_BASIC_INFO: i32 = 3;
    const THREAD_BASIC_INFO_COUNT: u32 =
        (std::mem::size_of::<ThreadBasicInfo>() / std::mem::size_of::<i32>()) as u32;

    let mut list: *mut u32 = std::ptr::null_mut();
    let mut count: u32 = 0;
    let task = unsafe { mach_task_self() };
    if unsafe { task_threads(task, &mut list, &mut count) } != 0 || list.is_null() {
        return Vec::new();
    }

    let threads = unsafe { std::slice::from_raw_parts(list, count as usize) };
    let mut result = Vec::with_capacity(threads.len());
    for &port in threads {
        let mut info = std::mem::MaybeUninit::<ThreadBasicInfo>::zeroed();
        let mut info_cnt = THREAD_BASIC_INFO_COUNT;
        let kr = unsafe {
            thread_info(
                port,
                THREAD_BASIC_INFO,
                info.as_mut_ptr().cast::<i32>(),
                &mut info_cnt,
            )
        };
        if kr == 0 {
            let info = unsafe { info.assume_init() };
            let cpu_us = (info.user_time.seconds as u64 + info.system_time.seconds as u64)
                * 1_000_000
                + info.user_time.microseconds as u64
                + info.system_time.microseconds as u64;
            result.push((port, cpu_us));
        }
        let _ = unsafe { mach_port_deallocate(task, port) };
    }

    let bytes = (count as usize) * std::mem::size_of::<u32>();
    let _ = unsafe { vm_deallocate(task, list as usize, bytes) };
    result
}

#[cfg(not(target_os = "macos"))]
fn snapshot_threads() -> Vec<(u32, u64)> {
    Vec::new()
}

fn make_stereo_sine(rate: u32, seconds: usize) -> Vec<f32> {
    let frames = rate as usize * seconds;
    let mut stereo = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        let s = 0.45 * (2.0 * PI * 440.0 * i as f32 / rate as f32).sin()
            + 0.15 * (2.0 * PI * 1_760.0 * i as f32 / rate as f32).sin();
        stereo.push(s);
        stereo.push(s * 0.9);
    }
    stereo
}

fn summarize(mut values: Vec<f64>) -> (f64, f64, f64) {
    values.sort_by(f64::total_cmp);
    let min = values[0];
    let max = values[values.len() - 1];
    let median = values[values.len() / 2];
    (median, min, max)
}

fn fold_stereo_into(interleaved: &[f32], mono_out: &mut Vec<f32>) -> AudioLevel {
    mono_out.clear();
    let mut sum_sq = 0.0f64;
    let mut peak = 0.0f32;
    let mut count = 0usize;
    for &[l, r] in interleaved.as_chunks::<2>().0 {
        let m = 0.5 * (l + r);
        mono_out.push(m);
        let a = m.abs();
        if a > peak {
            peak = a;
        }
        let v = f64::from(m);
        sum_sq += v * v;
        count += 1;
    }
    let rms = if count > 0 {
        (sum_sq / count as f64).sqrt() as f32
    } else {
        0.0
    };
    AudioLevel { rms, peak }
}

struct PlacementRun {
    callback_total_ms: f64,
    consumer_total_ms: f64,
    output_samples: usize,
    checksum: f64,
}

fn run_callback_side_resample(stereo: &[f32], rate: u32, chunk_frames: usize) -> PlacementRun {
    let (mut tx, mut rx) = spsc_ring(rate as usize * 2);
    let meter = LevelMeter::new();
    let mut resampler = StreamingResampler::new(rate, 1).expect("resampler");
    let mut mono = Vec::with_capacity(chunk_frames);
    let mut resampled = Vec::with_capacity(chunk_frames);
    let mut consumer_out =
        Vec::with_capacity((stereo.len() / 2) * SAMPLE_RATE as usize / rate as usize + 64);

    let mut cb_ns = 0u128;
    let mut cons_ns = 0u128;

    for chunk in stereo.chunks(chunk_frames * 2) {
        let t0 = Instant::now();
        let lvl = fold_stereo_into(chunk, &mut mono);
        meter.update(lvl);
        resampled.clear();
        resampler.process_mono(&mono, &mut resampled);
        tx.push_slice(&resampled);
        cb_ns += t0.elapsed().as_nanos();

        let t1 = Instant::now();
        rx.drain_into(&mut consumer_out);
        cons_ns += t1.elapsed().as_nanos();
    }
    let t0 = Instant::now();
    resampled.clear();
    resampler.flush(&mut resampled);
    tx.push_slice(&resampled);
    cb_ns += t0.elapsed().as_nanos();

    let t1 = Instant::now();
    rx.drain_into(&mut consumer_out);
    cons_ns += t1.elapsed().as_nanos();

    let checksum: f64 = consumer_out.iter().map(|&x| f64::from(x).abs()).sum();
    black_box(meter.current());
    PlacementRun {
        callback_total_ms: cb_ns as f64 / 1e6,
        consumer_total_ms: cons_ns as f64 / 1e6,
        output_samples: consumer_out.len(),
        checksum,
    }
}

fn run_consumer_side_resample(stereo: &[f32], rate: u32, chunk_frames: usize) -> PlacementRun {
    let (mut tx, mut rx) = spsc_ring(rate as usize * 2);
    let meter = LevelMeter::new();
    let mut resampler = StreamingResampler::new(rate, 1).expect("resampler");
    let mut mono = Vec::with_capacity(chunk_frames);
    let mut raw = Vec::with_capacity(chunk_frames * 2);
    let mut consumer_out =
        Vec::with_capacity((stereo.len() / 2) * SAMPLE_RATE as usize / rate as usize + 64);

    let mut cb_ns = 0u128;
    let mut cons_ns = 0u128;

    for chunk in stereo.chunks(chunk_frames * 2) {
        let t0 = Instant::now();
        let lvl = fold_stereo_into(chunk, &mut mono);
        meter.update(lvl);
        tx.push_slice(&mono);
        cb_ns += t0.elapsed().as_nanos();

        let t1 = Instant::now();
        raw.clear();
        if rx.drain_into(&mut raw) > 0 {
            resampler.process_mono(&raw, &mut consumer_out);
        }
        cons_ns += t1.elapsed().as_nanos();
    }
    let t1 = Instant::now();
    raw.clear();
    if rx.drain_into(&mut raw) > 0 {
        resampler.process_mono(&raw, &mut consumer_out);
    }
    resampler.flush(&mut consumer_out);
    cons_ns += t1.elapsed().as_nanos();

    let checksum: f64 = consumer_out.iter().map(|&x| f64::from(x).abs()).sum();
    black_box(meter.current());
    PlacementRun {
        callback_total_ms: cb_ns as f64 / 1e6,
        consumer_total_ms: cons_ns as f64 / 1e6,
        output_samples: consumer_out.len(),
        checksum,
    }
}

fn benchmark_resampler_placement(rate: u32, seconds: usize, chunk_frames: usize, trials: usize) {
    let stereo = make_stereo_sine(rate, seconds);
    let callbacks = (rate as usize * seconds).div_ceil(chunk_frames) as f64;
    let mut cb_side_cb_ms = Vec::with_capacity(trials);
    let mut cb_side_total_ms = Vec::with_capacity(trials);
    let mut cons_side_cb_ms = Vec::with_capacity(trials);
    let mut cons_side_total_ms = Vec::with_capacity(trials);

    for _ in 0..trials {
        let a = run_callback_side_resample(&stereo, rate, chunk_frames);
        let b = run_consumer_side_resample(&stereo, rate, chunk_frames);
        assert_eq!(a.output_samples, b.output_samples);
        assert!((a.checksum - b.checksum).abs() < 1e-2);

        cb_side_cb_ms.push(a.callback_total_ms);
        cb_side_total_ms.push(a.callback_total_ms + a.consumer_total_ms);
        cons_side_cb_ms.push(b.callback_total_ms);
        cons_side_total_ms.push(b.callback_total_ms + b.consumer_total_ms);
    }

    let (a_cb_med, a_cb_min, a_cb_max) = summarize(cb_side_cb_ms);
    let (a_tot_med, a_tot_min, a_tot_max) = summarize(cb_side_total_ms);
    let (b_cb_med, b_cb_min, b_cb_max) = summarize(cons_side_cb_ms);
    let (b_tot_med, b_tot_min, b_tot_max) = summarize(cons_side_total_ms);

    println!(
        "\n=== Resampling placement ({rate} Hz stereo, {seconds}s audio, {chunk_frames}-frame chunks, n={trials} interleaved) ==="
    );
    println!(
        "  Callback-side resample : callback={a_cb_med:.3} ms [{a_cb_min:.3}..{a_cb_max:.3}] ({:.2} us/cb), total={a_tot_med:.3} ms [{a_tot_min:.3}..{a_tot_max:.3}] ({:.4}% of realtime)",
        a_cb_med * 1_000.0 / callbacks,
        (a_tot_med / (seconds as f64 * 1_000.0)) * 100.0
    );
    println!(
        "  Consumer-side resample : callback={b_cb_med:.3} ms [{b_cb_min:.3}..{b_cb_max:.3}] ({:.2} us/cb), total={b_tot_med:.3} ms [{b_tot_min:.3}..{b_tot_max:.3}] ({:.4}% of realtime)",
        b_cb_med * 1_000.0 / callbacks,
        (b_tot_med / (seconds as f64 * 1_000.0)) * 100.0
    );
    println!(
        "  RT callback ratio: {:.1}x less work on RT thread",
        a_cb_med / b_cb_med.max(1e-9)
    );
}

fn benchmark_realtime_cpu(trials: usize, duration_secs: f64) {
    let rate = 48_000u32;
    let chunk_frames = 256usize;
    let period = Duration::from_secs_f64(chunk_frames as f64 / f64::from(rate));
    let stereo_chunk = make_stereo_sine(rate, 1)[..chunk_frames * 2].to_vec();

    let mut rec_tot = Vec::with_capacity(trials);
    let mut rec_usr = Vec::with_capacity(trials);
    let mut rec_sys = Vec::with_capacity(trials);

    let mut pre_tot = Vec::with_capacity(trials);
    let mut pre_usr = Vec::with_capacity(trials);
    let mut pre_sys = Vec::with_capacity(trials);

    let mut noop_tot = Vec::with_capacity(trials);
    let mut noop_usr = Vec::with_capacity(trials);
    let mut noop_sys = Vec::with_capacity(trials);

    let mut idle_tot = Vec::with_capacity(trials);

    for _ in 0..trials {
        {
            let (mut tx, mut rx) = spsc_ring(rate as usize * 5);
            let meter = Arc::new(LevelMeter::new());
            let stop = Arc::new(AtomicBool::new(false));
            let p_meter = Arc::clone(&meter);
            let p_stop = Arc::clone(&stop);
            let chunk = stereo_chunk.clone();

            let cpu0 = process_cpu_time();
            let wall0 = Instant::now();

            let producer = thread::spawn(move || {
                let mut mono = Vec::with_capacity(chunk_frames);
                let mut next_tick = Instant::now();
                while !p_stop.load(Ordering::Acquire) {
                    let lvl = fold_stereo_into(&chunk, &mut mono);
                    p_meter.update(lvl);
                    tx.push_slice(&mono);
                    next_tick += period;
                    if let Some(rem) = next_tick.checked_duration_since(Instant::now()) {
                        thread::sleep(rem);
                    }
                }
            });

            let mut resampler = StreamingResampler::new(rate, 1).expect("resampler");
            let mut raw = Vec::with_capacity(4_096);
            let mut out = Vec::with_capacity(40_000);
            let target = Duration::from_secs_f64(duration_secs);
            while wall0.elapsed() < target {
                raw.clear();
                if rx.drain_into(&mut raw) > 0 {
                    resampler.process_mono(&raw, &mut out);
                }
                black_box(meter.current());
                thread::sleep(Duration::from_millis(20));
            }
            stop.store(true, Ordering::Release);
            producer.join().expect("producer");
            raw.clear();
            if rx.drain_into(&mut raw) > 0 {
                resampler.process_mono(&raw, &mut out);
            }
            resampler.flush(&mut out);
            black_box(out.len());

            let wall = wall0.elapsed().as_secs_f64();
            let d = process_cpu_time().delta(cpu0);
            rec_tot.push((d.total() / wall) * 100.0);
            rec_usr.push((d.user_s / wall) * 100.0);
            rec_sys.push((d.sys_s / wall) * 100.0);
        }

        {
            let preroll_cap = (rate as usize * 250) / 1_000;
            let meter = Arc::new(LevelMeter::new());
            let stop = Arc::new(AtomicBool::new(false));
            let p_meter = Arc::clone(&meter);
            let p_stop = Arc::clone(&stop);
            let chunk = stereo_chunk.clone();

            let cpu0 = process_cpu_time();
            let wall0 = Instant::now();

            let producer = thread::spawn(move || {
                let mut mono = Vec::with_capacity(chunk_frames);
                let mut ring = vec![0.0f32; preroll_cap];
                let mut wp = 0usize;
                let mut next_tick = Instant::now();
                while !p_stop.load(Ordering::Acquire) {
                    let lvl = fold_stereo_into(&chunk, &mut mono);
                    p_meter.update(lvl);
                    for &s in &mono {
                        ring[wp] = s;
                        wp += 1;
                        if wp == preroll_cap {
                            wp = 0;
                        }
                    }
                    next_tick += period;
                    if let Some(rem) = next_tick.checked_duration_since(Instant::now()) {
                        thread::sleep(rem);
                    }
                }
                black_box(ring[0]);
            });

            thread::sleep(Duration::from_secs_f64(duration_secs));
            stop.store(true, Ordering::Release);
            producer.join().expect("preroll producer");

            let wall = wall0.elapsed().as_secs_f64();
            let d = process_cpu_time().delta(cpu0);
            pre_tot.push((d.total() / wall) * 100.0);
            pre_usr.push((d.user_s / wall) * 100.0);
            pre_sys.push((d.sys_s / wall) * 100.0);
        }

        {
            let stop = Arc::new(AtomicBool::new(false));
            let p_stop = Arc::clone(&stop);
            let cpu0 = process_cpu_time();
            let wall0 = Instant::now();

            let producer = thread::spawn(move || {
                let mut next_tick = Instant::now();
                while !p_stop.load(Ordering::Acquire) {
                    next_tick += period;
                    if let Some(rem) = next_tick.checked_duration_since(Instant::now()) {
                        thread::sleep(rem);
                    }
                }
            });

            thread::sleep(Duration::from_secs_f64(duration_secs));
            stop.store(true, Ordering::Release);
            producer.join().expect("noop producer");

            let wall = wall0.elapsed().as_secs_f64();
            let d = process_cpu_time().delta(cpu0);
            noop_tot.push((d.total() / wall) * 100.0);
            noop_usr.push((d.user_s / wall) * 100.0);
            noop_sys.push((d.sys_s / wall) * 100.0);
        }

        {
            let cpu0 = process_cpu_time();
            let wall0 = Instant::now();
            thread::sleep(Duration::from_secs_f64(duration_secs));
            let wall = wall0.elapsed().as_secs_f64();
            let d = process_cpu_time().delta(cpu0);
            idle_tot.push((d.total() / wall) * 100.0);
        }
    }

    let (rt, rt_min, rt_max) = summarize(rec_tot);
    let (ru, _, _) = summarize(rec_usr);
    let (rs, _, _) = summarize(rec_sys);
    let (pt, pt_min, pt_max) = summarize(pre_tot);
    let (pu, _, _) = summarize(pre_usr);
    let (ps, _, _) = summarize(pre_sys);
    let (nt, nt_min, nt_max) = summarize(noop_tot);
    let (nu, _, _) = summarize(noop_usr);
    let (ns, _, _) = summarize(noop_sys);
    let (it, it_min, it_max) = summarize(idle_tot);

    println!(
        "\n=== Real-time process CPU (getrusage, 48 kHz stereo 256-frame callbacks @ 187.5 Hz, {duration_secs:.1}s x {trials} runs) ==="
    );
    println!(
        "  Active recording (fold+SPSC+resample) : median {rt:.3}% [{rt_min:.3}%..{rt_max:.3}%] (user={ru:.3}%, sys={rs:.3}%)"
    );
    println!(
        "  Always-open PreRoll (250ms, idle app) : median {pt:.3}% [{pt_min:.3}%..{pt_max:.3}%] (user={pu:.3}%, sys={ps:.3}%)"
    );
    println!(
        "  No-op 187.5 Hz wakeup baseline        : median {nt:.3}% [{nt_min:.3}%..{nt_max:.3}%] (user={nu:.3}%, sys={ns:.3}%)"
    );
    println!(
        "  Idle (preroll_ms=0, no stream open)   : median {it:.4}% [{it_min:.4}%..{it_max:.4}%]"
    );
}

fn benchmark_start_latency_and_idle_threads() {
    println!("\n=== Idle thread audit & start latency ===");
    let before_new = snapshot_threads();
    let mic = MicAudioSource::new();
    let after_new = snapshot_threads();
    println!(
        "  OS threads before MicAudioSource::new(): {} -> after: {} (spawned by inflect-audio: {})",
        before_new.len(),
        after_new.len(),
        after_new.len().saturating_sub(before_new.len())
    );

    let idle_t0 = snapshot_threads();
    let idle_cpu0 = process_cpu_time();
    thread::sleep(Duration::from_millis(1_500));
    let idle_t1 = snapshot_threads();
    let idle_cpu_d = process_cpu_time().delta(idle_cpu0);
    let total_thread_cpu_us: u64 = idle_t1
        .iter()
        .map(|(port, after)| {
            let before = idle_t0
                .iter()
                .find(|(p, _)| p == port)
                .map_or(0, |(_, b)| *b);
            after.saturating_sub(before)
        })
        .sum();
    println!(
        "  Idle 1.5s with MicAudioSource::new() (preroll_ms=0): threads={}, thread_cpu_delta={} us, process_cpu_delta={:.3} ms",
        idle_t1.len(),
        total_thread_cpu_us,
        idle_cpu_d.total() * 1_000.0
    );

    let devices = mic.list_devices().unwrap_or_default();
    let after_list = snapshot_threads();
    let hal_t0 = snapshot_threads();
    let hal_cpu0 = process_cpu_time();
    thread::sleep(Duration::from_secs(1));
    let hal_t1 = snapshot_threads();
    let hal_cpu_d = process_cpu_time().delta(hal_cpu0);
    let hal_thread_cpu_us: u64 = hal_t1
        .iter()
        .map(|(port, after)| {
            let before = hal_t0
                .iter()
                .find(|(p, _)| p == port)
                .map_or(0, |(_, b)| *b);
            after.saturating_sub(before)
        })
        .sum();
    println!(
        "  After list_devices() ({} input devices): OS threads={} (CoreAudio HAL client), 1.0s idle thread_cpu_delta={} us, process_cpu_delta={:.3} ms",
        devices.len(),
        after_list.len(),
        hal_thread_cpu_us,
        hal_cpu_d.total() * 1_000.0
    );

    drop(mic);

    if devices.is_empty() {
        println!(
            "  Real hardware cold start -> first sample: NOT MEASURABLE on this Mac mini (0 input devices attached)"
        );
    }

    let mut pushed = PushedAudioSource::with_warm_policy(WarmPolicy {
        unload_after_idle_secs: None,
        preroll_ms: 250,
    });
    let pre_chunk = vec![0.1f32; (SAMPLE_RATE as usize * 250) / 1_000];
    let mut handoff_us = Vec::new();
    for _ in 0..9 {
        pushed.push_pcm(&pre_chunk, SAMPLE_RATE, 1).expect("push");
        let t0 = Instant::now();
        pushed.start(None).expect("start");
        let mut out = Vec::new();
        let n = pushed.drain(&mut out).expect("drain");
        let elapsed_us = t0.elapsed().as_secs_f64() * 1e6;
        assert_eq!(n, pre_chunk.len());
        handoff_us.push(elapsed_us);
        let _ = pushed.stop();
    }
    let (h_med, h_min, h_max) = summarize(handoff_us);
    println!(
        "  Software preroll start -> first sample (250ms pre-roll, n=9): median {h_med:.1} us [{h_min:.1}..{h_max:.1}]"
    );

    let vad = VoiceActivityDetector::new();
    let audio_10s = make_stereo_sine(SAMPLE_RATE, 10)[..SAMPLE_RATE as usize * 10].to_vec();
    let mut vad_ms = Vec::new();
    for _ in 0..9 {
        let t0 = Instant::now();
        let bounds = vad.speech_bounds(&audio_10s);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1_000.0;
        black_box(bounds);
        vad_ms.push(elapsed_ms);
    }
    let (v_med, v_min, v_max) = summarize(vad_ms);
    println!(
        "  VAD speech_bounds on 10s 16k mono (n=9): median {v_med:.3} ms [{v_min:.3}..{v_max:.3}]"
    );
}

fn main() {
    let cores = thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);
    println!("inflect-audio benchmark (logical cores={cores})");

    benchmark_start_latency_and_idle_threads();
    benchmark_resampler_placement(48_000, 10, 512, 9);
    benchmark_resampler_placement(44_100, 10, 512, 9);
    benchmark_realtime_cpu(5, 1.5);
}
