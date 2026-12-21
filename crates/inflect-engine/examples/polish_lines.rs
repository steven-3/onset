//! Polishes each line of stdin in one mode through the real engine and prints one line per
//! input (line breaks in an output as "\n"), to compare two builds on the same texts.
//!
//!   INFLECT_HOME=<scratch> INFLECT_MODELS_DIR=<models> polish_lines <mode id> < texts.txt

use inflect_core::{DataPaths, ModeId};
use inflect_engine::Engine;
use std::io::{BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mode = ModeId::new(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "clean".to_owned()),
    );
    let engine = match DataPaths::resolve().and_then(Engine::new) {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let text = match engine.polish_text(&line, Some(&mode), Some(10_000)) {
            Ok(run) => run.final_text,
            Err(err) => format!("<error: {err}>"),
        };
        let _ = writeln!(out, "{}", text.replace('\n', "\\n"));
    }
    ExitCode::SUCCESS
}
