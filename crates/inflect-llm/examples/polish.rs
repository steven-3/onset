use inflect_core::{LlmProvider, LlmRequest, ProviderId};
use inflect_llm::{LocalLlamaOptions, LocalLlamaProvider};
use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process;
use std::time::{Duration, Instant};

const DEFAULT_SYSTEM_PROMPT: &str = "You clean up spoken dictation transcripts. Remove filler words (um, uh, like, you know, so), fix grammar and punctuation, preserve the speaker's exact meaning and tone, and output only the cleaned text with no preamble or quotes.";

fn main() {
    let mut args = env::args().skip(1);
    let mut model_path: Option<PathBuf> = None;
    let mut worker_path: Option<PathBuf> = None;
    let mut system_prompt = DEFAULT_SYSTEM_PROMPT.to_owned();
    let mut max_tokens = 192u32;
    let mut timeout_ms = 15_000u64;
    let mut idle_ms = 30_000u64;
    let mut runs = 1usize;
    let mut text_parts: Vec<String> = Vec::new();

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => model_path = args.next().map(PathBuf::from),
            "--worker" => worker_path = args.next().map(PathBuf::from),
            "--system" => {
                if let Some(s) = args.next() {
                    system_prompt = s;
                }
            }
            "--max-tokens" => {
                if let Some(s) = args.next() {
                    max_tokens = s.parse().expect("invalid --max-tokens");
                }
            }
            "--timeout-ms" => {
                if let Some(s) = args.next() {
                    timeout_ms = s.parse().expect("invalid --timeout-ms");
                }
            }
            "--idle-ms" => {
                if let Some(s) = args.next() {
                    idle_ms = s.parse().expect("invalid --idle-ms");
                }
            }
            "--runs" => {
                if let Some(s) = args.next() {
                    runs = s.parse().expect("invalid --runs");
                }
            }
            other => text_parts.push(other.to_owned()),
        }
    }

    let Some(model_path) = model_path else {
        eprintln!(
            "usage: polish --model <path.gguf> [--worker <bin>] [--runs <n>] <transcript text>"
        );
        process::exit(2);
    };
    let user_prompt = text_parts.join(" ");
    if user_prompt.trim().is_empty() {
        eprintln!("error: transcript text is required");
        process::exit(2);
    }

    let provider = LocalLlamaProvider::with_options(
        ProviderId::new("local"),
        model_path,
        LocalLlamaOptions {
            unload_after_idle: Some(Duration::from_millis(idle_ms)),
            worker_binary: worker_path,
            ..LocalLlamaOptions::default()
        },
    );

    for run in 0..runs {
        let req = LlmRequest {
            system_prompt: system_prompt.clone(),
            user_prompt: user_prompt.clone(),
            max_tokens,
            temperature: 0.0,
            deadline: Instant::now() + Duration::from_millis(timeout_ms),
        };
        let started = Instant::now();
        let mut ttft: Option<Duration> = None;
        let mut stdout = io::stdout().lock();

        if runs > 1 {
            let _ = writeln!(stdout, "--- run {} ---", run + 1);
        }

        let resp = match provider.complete(&req, &mut |tok| {
            if ttft.is_none() {
                ttft = Some(started.elapsed());
            }
            let _ = write!(stdout, "{tok}");
            let _ = stdout.flush();
        }) {
            Ok(r) => r,
            Err(err) => {
                eprintln!("\nerror: {err}");
                process::exit(1);
            }
        };

        let total = started.elapsed();
        let _ = writeln!(stdout);
        let _ = writeln!(
            stdout,
            "[timings] ttft_ms={} total_ms={} prompt_tokens={:?} completion_tokens={:?} worker_pid={:?}",
            ttft.map(|d| d.as_millis()).unwrap_or(0),
            total.as_millis(),
            resp.prompt_tokens,
            resp.completion_tokens,
            provider.worker_pid(),
        );
    }

    provider.unload();
}
