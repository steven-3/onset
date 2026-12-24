//! Transcribes a list of recordings with a loaded model, each with its own hints, and prints one
//! JSON line for each: for measuring what hints do. Input lines: `path<TAB>hint|hint|...`.
use inflect_core::{SttEngine, SttOptions};
use inflect_stt::TranscribeCppEngine;
use std::io::BufRead;
use std::path::PathBuf;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let model = PathBuf::from(&args[0]);
    let words = args.iter().any(|a| a == "--word-timings");
    let dump = std::env::var("TRANSCRIBE_DUMP_DIR").ok().map(PathBuf::from);
    #[cfg(feature = "native")]
    let mut engine = TranscribeCppEngine::in_process();
    #[cfg(not(feature = "native"))]
    let mut engine = TranscribeCppEngine::new();
    engine.load(&model).expect("load");
    for line in std::io::stdin().lock().lines() {
        let line = line.expect("line");
        let (path, hints) = line.split_once('\t').unwrap_or((&line, ""));
        let mut reader = hound::WavReader::open(path).expect("wav");
        let audio: Vec<f32> = reader
            .samples::<i16>()
            .map(|s| f32::from(s.expect("sample")) / 32768.0)
            .collect();
        let hints: Vec<String> = hints
            .split('|')
            .filter(|h| !h.is_empty())
            .map(str::to_owned)
            .collect();
        let opts = SttOptions {
            names: hints.clone(),
            hints,
            word_timings: words,
            ..SttOptions::default()
        };
        let started = Instant::now();
        let heard = engine.transcribe(&audio, &opts);
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        let (text, segments) = heard.map_or_else(
            |e| (format!("ERROR {e}"), Vec::new()),
            |t| (t.text, t.segments),
        );
        if let Some(dump) = &dump {
            let to = PathBuf::from(path).with_extension("ctc");
            let _ = std::fs::rename(dump.join("ctc.logits.f32"), to);
        }
        let segments: Vec<_> = segments
            .iter()
            .map(|s| serde_json::json!([s.text, s.start_ms, s.end_ms]))
            .collect();
        println!(
            "{}",
            serde_json::json!({"wav": path, "text": text, "ms": ms, "words": segments})
        );
    }
}
