//! What one engine costs without its models: the time from the end of speech to the paste, and the
//! memory at rest and after dictations. One engine per process: `measure rust|blood [dictations]`.

#[path = "sequences/stage.rs"]
#[allow(dead_code, unused_must_use)]
mod stage;

use inflect_core::{DataPaths, HotkeyEventKind, ModelId, Settings};
use rust_engine::LogMode;
use stage::{Ear, Stage};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The memory of this process that nobody else has, in MB.
fn footprint() -> f64 {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the call fills the struct of the version it is asked for.
    let info = unsafe {
        let went = libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast());
        assert_eq!(went, 0);
        info.assume_init()
    };
    info.ri_phys_footprint as f64 / 1_048_576.0
}

macro_rules! measure {
    ($engine:ty, $count:expr) => {{
        let folder = std::env::temp_dir().join(format!("onset-measure-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let stage = Stage::new();
        stage.set(|s| s.is_instant = true);
        let before = footprint();
        let engine = <$engine>::with_adapters_and_log_mode(DataPaths::from_root(&folder), stage.adapters(), LogMode::File).unwrap();
        engine.set_observer(Some(Arc::new(Ear(stage.clone()))));
        engine.start().unwrap();
        engine.update_settings(Settings { speech_model: Some(ModelId::new("cohere-nano")), ..engine.settings() }).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        let at_rest = footprint();
        let mut times = Vec::new();
        for i in 0..$count {
            let loudness = 0.2 + 0.004 * (i % 150) as f32;
            stage.press(HotkeyEventKind::Down, i * 10_000);
            // Five seconds, in the pieces a microphone brings.
            for piece in 0..50 {
                let sound = (0..1_600).map(|n| ((piece * 1_600 + n) as f32 / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * loudness);
                stage.set(|s| {
                    s.said.clear();
                    s.said.push((loudness, "um send the report to the team on friday and call me back when you can".to_owned()));
                    s.chunks.push_back(sound.collect());
                });
                std::thread::sleep(Duration::from_millis(1));
            }
            std::thread::sleep(Duration::from_millis(40));
            stage.state().pasted_at = None;
            let from = Instant::now();
            stage.press(HotkeyEventKind::Up, i * 10_000 + 5_000);
            let pasted = loop {
                if let Some(at) = stage.state().pasted_at {
                    break at;
                }
                assert!(from.elapsed() < Duration::from_secs(5), "nothing was pasted");
                std::thread::sleep(Duration::from_micros(200));
            };
            times.push((pasted - from).as_secs_f64() * 1_000.0);
            std::thread::sleep(Duration::from_millis(60));
            // What the made-up computer noted is not the engine's.
            stage.state().seen.clear();
        }
        std::thread::sleep(Duration::from_secs(1));
        let after = footprint();
        times.sort_by(f64::total_cmp);
        let at = |part: f64| times[((times.len() - 1) as f64 * part) as usize];
        println!(
            "paste after {:.1} ms (fastest {:.1}, one in ten over {:.1}); memory {:.1} MB before the engine, {:.1} at rest, {:.1} after {} dictations",
            at(0.5), at(0.0), at(0.9), before, at_rest, after, $count
        );
        stage.end();
        engine.shutdown().unwrap();
        let _ = std::fs::remove_dir_all(&folder);
    }};
}

fn main() {
    let which = std::env::args().nth(1).expect("rust or blood");
    let count: u64 = std::env::args().nth(2).map_or(100, |it| it.parse().unwrap());
    if which == "blood" {
        measure!(inflect_engine::Engine, count);
    } else {
        measure!(rust_engine::Engine, count);
    }
}
