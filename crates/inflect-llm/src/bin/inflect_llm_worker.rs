use inflect_core::end_process;
#[cfg(windows)]
use inflect_core::windows_helper::{disable_power_throttling, suppress_error_dialogs};
use inflect_llm::worker_protocol::{WorkerEvent, WorkerRequest};
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{LlamaChatMessage, LlamaChatTemplate, LlamaModel};
use llama_cpp_2::token::LlamaToken;
use std::env;
use std::io::{self, BufRead, BufReader, Write};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

fn spawn_stdin_reader(
    cancelled_up_to: Arc<AtomicU64>,
) -> io::Result<mpsc::Receiver<Result<WorkerRequest, String>>> {
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("inflect-llm-stdin".to_owned())
        .spawn(move || {
            let mut stdin = BufReader::new(io::stdin());
            let mut line = String::new();
            loop {
                line.clear();
                match stdin.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        cancelled_up_to.store(u64::MAX, Ordering::Release);
                        break;
                    }
                    Ok(_) => {}
                }
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let item = match serde_json::from_str::<WorkerRequest>(trimmed) {
                    Ok(WorkerRequest::Cancel { id }) => {
                        cancelled_up_to.fetch_max(id, Ordering::Release);
                        continue;
                    }
                    Ok(WorkerRequest::Shutdown) => {
                        let _ = tx.send(Ok(WorkerRequest::Shutdown));
                        break;
                    }
                    Ok(req) => Ok(req),
                    Err(err) => Err(format!("invalid worker request JSON: {err}")),
                };
                if tx.send(item).is_err() {
                    break;
                }
            }
        })?;
    Ok(rx)
}

fn is_cancelled(cancelled_up_to: &AtomicU64, request_id: u64) -> bool {
    cancelled_up_to.load(Ordering::Acquire) >= request_id
}

struct Args {
    model: PathBuf,
    context_size: u32,
    n_gpu_layers: u32,
    threads: Option<i32>,
    idle_timeout_ms: Option<u64>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = env::args().skip(1);
    let mut model = None;
    let mut context_size = 2048u32;
    let mut n_gpu_layers = u32::MAX;
    let mut threads = None;
    let mut idle_timeout_ms = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--model" => {
                let val = args.next().ok_or("--model requires a path")?;
                model = Some(PathBuf::from(val));
            }
            "--ctx" => {
                let val = args.next().ok_or("--ctx requires a number")?;
                context_size = val.parse().map_err(|_| format!("invalid --ctx '{val}'"))?;
            }
            "--gpu-layers" => {
                let val = args.next().ok_or("--gpu-layers requires a number")?;
                n_gpu_layers = val
                    .parse()
                    .map_err(|_| format!("invalid --gpu-layers '{val}'"))?;
            }
            "--threads" => {
                let val = args.next().ok_or("--threads requires a number")?;
                threads = Some(
                    val.parse()
                        .map_err(|_| format!("invalid --threads '{val}'"))?,
                );
            }
            "--idle-timeout-ms" => {
                let val = args.next().ok_or("--idle-timeout-ms requires a number")?;
                idle_timeout_ms = Some(
                    val.parse()
                        .map_err(|_| format!("invalid --idle-timeout-ms '{val}'"))?,
                );
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }

    let model = model.ok_or("missing required --model <path>")?;
    Ok(Args {
        model,
        context_size: context_size.max(256),
        n_gpu_layers,
        threads,
        idle_timeout_ms,
    })
}

fn emit(out: &mut impl Write, event: &WorkerEvent) {
    if let Ok(json) = serde_json::to_string(event) {
        let _ = writeln!(out, "{json}");
        let _ = out.flush();
    }
}

fn main() {
    #[cfg(windows)]
    suppress_error_dialogs();
    #[cfg(windows)]
    disable_power_throttling();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            emit(&mut stdout, &WorkerEvent::Error { message: msg });
            end_process(2);
        }
    };

    let load_start = Instant::now();
    let mut backend = match LlamaBackend::init() {
        Ok(b) => b,
        Err(err) => {
            emit(
                &mut stdout,
                &WorkerEvent::Error {
                    message: format!("failed to initialize llama backend: {err}"),
                },
            );
            end_process(1);
        }
    };
    backend.void_logs();

    let model_params = LlamaModelParams::default().with_n_gpu_layers(args.n_gpu_layers);
    let model = match LlamaModel::load_from_file(&backend, &args.model, &model_params) {
        Ok(m) => m,
        Err(err) => {
            emit(
                &mut stdout,
                &WorkerEvent::Error {
                    message: format!("failed to load model {}: {err}", args.model.display()),
                },
            );
            end_process(1);
        }
    };

    let batch_size = args.context_size.min(512);
    // llama.cpp keeps memory for the scores of every token it takes in one step, over 300 MB for
    // 512. A pass while writing takes 88 at most, so 128 never splits one.
    let step_size = batch_size.min(128);
    let mut ctx_params = LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(args.context_size))
        .with_n_batch(batch_size)
        .with_n_ubatch(step_size);
    if cannot_step_back(&model) {
        ctx_params = ctx_params
            .with_n_seq_max(SEQUENCES_WITH_SAVED_STATES)
            .with_kv_unified(true);
    }
    if let Some(threads) = args.threads {
        ctx_params = ctx_params
            .with_n_threads(threads)
            .with_n_threads_batch(threads);
    }

    let mut ctx = match model.new_context(&backend, ctx_params) {
        Ok(c) => c,
        Err(err) => {
            emit(
                &mut stdout,
                &WorkerEvent::Error {
                    message: format!("failed to create llama context: {err}"),
                },
            );
            end_process(1);
        }
    };

    let template_raw = model
        .chat_template(None)
        .ok()
        .and_then(|t| t.to_str().ok().map(ToOwned::to_owned));

    let cancelled_up_to = Arc::new(AtomicU64::new(0));
    let rx = match spawn_stdin_reader(Arc::clone(&cancelled_up_to)) {
        Ok(rx) => rx,
        Err(err) => {
            emit(
                &mut stdout,
                &WorkerEvent::Error {
                    message: format!("failed to start stdin reader thread: {err}"),
                },
            );
            end_process(1);
        }
    };

    let load_ms = u64::try_from(load_start.elapsed().as_millis()).unwrap_or(u64::MAX);
    emit(&mut stdout, &WorkerEvent::Ready { load_ms });

    let idle_timeout = args.idle_timeout_ms.map(Duration::from_millis);
    // Tokens whose state the context still holds from the last request. For a model that cannot
    // step back, the ones whose state is saved in `INSTRUCTIONS`.
    let mut cached: Vec<LlamaToken> = Vec::new();
    let mut batch = LlamaBatch::new(batch_size as usize, 1);

    loop {
        let cmd = match idle_timeout {
            Some(timeout) => match rx.recv_timeout(timeout) {
                Ok(cmd) => cmd,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            },
            None => match rx.recv() {
                Ok(cmd) => cmd,
                Err(_) => break,
            },
        };

        match cmd {
            Ok(WorkerRequest::Shutdown) => break,
            Ok(WorkerRequest::Cancel { .. }) => {}
            Err(message) => {
                emit(&mut stdout, &WorkerEvent::Error { message });
            }
            Ok(WorkerRequest::Complete {
                id,
                system_prompt,
                user_prompt,
                max_tokens,
                temperature,
                timeout_ms,
            }) => {
                let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                if let Err(message) = run_completion(
                    id,
                    &cancelled_up_to,
                    &model,
                    &mut ctx,
                    &mut batch,
                    template_raw.as_deref(),
                    &system_prompt,
                    &user_prompt,
                    max_tokens,
                    temperature,
                    args.context_size,
                    batch_size as usize,
                    deadline,
                    &mut cached,
                    &mut stdout,
                ) {
                    emit(&mut stdout, &WorkerEvent::Error { message });
                }
            }
        }
    }
    end_process(0)
}

// A GPU works on 8, 16, 32 or 64 tokens at a time, and one token more costs as much as the next
// step: on an M4 a pass with the 1.5B model takes 17 ms for 2 to 8 tokens, 27 ms up to 16, 45 ms up
// to 32 and 70 ms up to 64. With the token before it, a draft fills one of these steps.
const MAX_SPECULATIVE_DRAFT_TOKENS: usize = 63;
const MIN_ADAPTIVE_DRAFT_TOKENS: usize = 7;
const RESYNC_SINGLE_TOKEN_DRAFT_CAP: usize = 12;
/// The first draft fills the last pass over the prompt up to a multiple of this.
const PROMPT_PASS_STEP: usize = 32;

/// The next draft's length: twice as long after one that was right to its end, and short after one
/// that was not. Where a model leaves words out it often does so again soon.
fn next_draft_window(window: usize, all_right: bool) -> usize {
    if all_right {
        (window * 2 + 1).min(MAX_SPECULATIVE_DRAFT_TOKENS)
    } else {
        MIN_ADAPTIVE_DRAFT_TOKENS
    }
}

/// Some models (Qwen3.5) carry one state from word to word, so the context cannot drop the last
/// tokens again. For them it keeps copies of that state: the one before the draft under way, and
/// the one after the instructions every request of a mode starts with.
fn cannot_step_back(model: &LlamaModel) -> bool {
    model.is_recurrent() || model.is_hybrid()
}

const WRITING: i32 = 0;
const BEFORE_DRAFT: i32 = 1;
const INSTRUCTIONS: i32 = 2;
const SEQUENCES_WITH_SAVED_STATES: u32 = 3;
/// After a draft that was wrong, the tokens since the saved state are read again beside the next
/// draft. Past this many they are read without one, and the state after them is saved.
const MOST_READ_AGAIN: usize = 24;

/// How many tokens such a model writes without a draft after `wrong` drafts in a row that were
/// mostly wrong. One that puts a text into its own words would pay for each and gain nothing.
fn tokens_without_a_draft(wrong: u32) -> usize {
    if wrong < 2 { 0 } else { 1 << wrong.min(5) }
}

fn copy_state(ctx: &mut LlamaContext<'_>, from: i32, to: i32) -> Result<(), String> {
    let copied = ctx
        .clear_kv_cache_seq(u32::try_from(to).ok(), None, None)
        .and_then(|_| ctx.copy_kv_cache_seq(from, to, None, None));
    copied.map_err(|err| format!("failed to copy the state of {from} to {to}: {err}"))
}

/// Has the context hold the first tokens of `prompt`, the instructions, and returns how many.
fn read_instructions(
    ctx: &mut LlamaContext<'_>,
    batch: &mut LlamaBatch<'_>,
    batch_size: usize,
    prompt: &[LlamaToken],
    instructions: usize,
    saved: &mut Vec<LlamaToken>,
) -> Result<usize, String> {
    // The last token may be written together with the first words of a transcript.
    if !saved.is_empty() && prompt.starts_with(saved) && saved.len() + 4 >= instructions {
        copy_state(ctx, INSTRUCTIONS, WRITING)?;
        return Ok(saved.len());
    }
    saved.clear();
    ctx.clear_kv_cache();
    let head = &prompt[..instructions];
    for (part, tokens) in head.chunks(batch_size).enumerate() {
        batch.clear();
        for (offset, token) in tokens.iter().enumerate() {
            let at = (part * batch_size + offset) as i32;
            batch
                .add(*token, at, &[WRITING], false)
                .map_err(|err| format!("failed to add prompt token to batch: {err}"))?;
        }
        ctx.decode(batch)
            .map_err(|err| format!("prompt decode failed: {err}"))?;
    }
    copy_state(ctx, WRITING, INSTRUCTIONS)?;
    saved.extend_from_slice(head);
    Ok(instructions)
}

fn shared_start<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    a.iter().zip(b).take_while(|(a, b)| a == b).count()
}

/// Keeps what the context holds of `prompt` from the last request, and returns how much that is.
fn reuse_last_request(
    ctx: &mut LlamaContext<'_>,
    prompt: &[LlamaToken],
    cached: &mut Vec<LlamaToken>,
) -> usize {
    let shared = shared_start(cached, prompt).min(prompt.len() - 1);
    let kept = u32::try_from(shared)
        .ok()
        .filter(|&from| from > 0)
        .is_some_and(|from| matches!(ctx.clear_kv_cache_seq(Some(0), Some(from), None), Ok(true)));
    if !kept {
        ctx.clear_kv_cache();
    }
    // Until the request finishes cleanly the context holds a state nobody recorded.
    cached.clear();
    if kept { shared } else { 0 }
}

/// How many draft tokens fit beside `prompt` tokens in the pass that ends the prompt.
fn first_draft_window(prompt: usize) -> usize {
    (prompt + MIN_ADAPTIVE_DRAFT_TOKENS).next_multiple_of(PROMPT_PASS_STEP) - prompt
}

#[allow(clippy::too_many_arguments)]
fn run_completion(
    request_id: u64,
    cancelled_up_to: &AtomicU64,
    model: &LlamaModel,
    ctx: &mut LlamaContext<'_>,
    batch: &mut LlamaBatch<'_>,
    template_raw: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
    max_tokens: u32,
    temperature: f32,
    context_size: u32,
    batch_size: usize,
    deadline: Instant,
    cached: &mut Vec<LlamaToken>,
    stdout: &mut impl Write,
) -> Result<(), String> {
    let started = Instant::now();
    if is_cancelled(cancelled_up_to, request_id) {
        emit(stdout, &WorkerEvent::Cancelled);
        return Ok(());
    }
    if Instant::now() >= deadline {
        return Err("request deadline expired".to_owned());
    }

    let prompt = format_prompt(model, template_raw, system_prompt, user_prompt)?;
    let vocab = model.vocab();
    let mut prompt_tokens: Vec<LlamaToken> = Vec::with_capacity(prompt.len() / 3 + 16);
    vocab.tokenize_into(prompt.as_bytes(), &mut prompt_tokens, true, true);

    if prompt_tokens.is_empty() {
        return Err("prompt tokenized to zero tokens".to_owned());
    }
    if prompt_tokens.len() >= context_size as usize {
        return Err(format!(
            "prompt length ({} tokens) exceeds context size ({context_size})",
            prompt_tokens.len()
        ));
    }

    // Most edits keep the spoken words verbatim, so use the transcript's own tokens as
    // speculative drafts and verify them in parallel inside the same forward pass.
    let saves_states = cannot_step_back(model);
    let inner = extract_transcript_inner(user_prompt);
    let mut draft_source: Vec<LlamaToken> = Vec::new();
    if max_tokens > 1 && !inner.is_empty() {
        draft_source.reserve(inner.len() / 3 + 8);
        vocab.tokenize_into(inner.as_bytes(), &mut draft_source, false, false);
    }

    // Every request for a mode starts with the same instructions. Keep the state the context
    // already holds for that shared start and evaluate only what follows it. The last prompt
    // token is always evaluated again because sampling needs its logits.
    let total_prompt = prompt_tokens.len();
    let mut pos = if saves_states {
        let before_words = inner.as_ptr() as usize - user_prompt.as_ptr() as usize;
        let head = if user_prompt.is_empty() {
            // Only the instructions, to be read ahead: up to where any words would begin.
            let with_words = format_prompt(model, template_raw, system_prompt, "x")?;
            shared_start(prompt.as_bytes(), with_words.as_bytes())
        } else {
            prompt.find(user_prompt).map_or(0, |at| at + before_words)
        };
        let mut head_tokens = Vec::new();
        vocab.tokenize_into(&prompt.as_bytes()[..head], &mut head_tokens, true, true);
        let instructions = shared_start(&head_tokens, &prompt_tokens).min(total_prompt - 1);
        read_instructions(ctx, batch, batch_size, &prompt_tokens, instructions, cached)?
    } else {
        reuse_last_request(ctx, &prompt_tokens, cached)
    };

    let mut active_draft: Vec<LlamaToken> = Vec::with_capacity(MAX_SPECULATIVE_DRAFT_TOKENS);
    let mut draft_cursor: Option<usize> = None;
    let mut logit_start = 0i32;

    while pos < total_prompt {
        if is_cancelled(cancelled_up_to, request_id) {
            if !saves_states {
                *cached = prompt_tokens[..pos].to_vec();
            }
            emit(stdout, &WorkerEvent::Cancelled);
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("request deadline expired".to_owned());
        }
        batch.clear();
        let end = (pos + batch_size).min(total_prompt);
        for (offset, token) in prompt_tokens[pos..end].iter().enumerate() {
            let token_pos = (pos + offset) as i32;
            let is_last = pos + offset + 1 == total_prompt;
            batch
                .add(*token, token_pos, &[0], is_last)
                .map_err(|err| format!("failed to add prompt token to batch: {err}"))?;
        }
        if end == total_prompt {
            logit_start = batch.n_tokens() - 1;
        }
        if end == total_prompt && !saves_states {
            let space_in_batch = batch_size.saturating_sub(batch.n_tokens() as usize);
            let space_in_ctx = (context_size as usize).saturating_sub(total_prompt + 1);
            let space_in_gen = (max_tokens as usize).saturating_sub(1);
            let draft_cap = first_draft_window(batch.n_tokens() as usize)
                .min(space_in_batch)
                .min(space_in_ctx)
                .min(space_in_gen);
            let (proposed, cursor) =
                propose_draft(&draft_source, &[], None, draft_cap, Place::Unknown);
            draft_cursor = cursor;
            active_draft.clear();
            active_draft.extend_from_slice(proposed);
            for (i, &dtok) in active_draft.iter().enumerate() {
                batch
                    .add(dtok, (total_prompt + i) as i32, &[0], true)
                    .map_err(|err| format!("failed to add initial draft token to batch: {err}"))?;
            }
        }
        ctx.decode(batch)
            .map_err(|err| format!("prompt decode failed: {err}"))?;
        pos = end;
    }

    let mut sampler = FastSampler::new(temperature, 42);

    let mut held = prompt_tokens;
    // Where in `held` the state in `BEFORE_DRAFT` is, and how many tokens at its end the context
    // lost with a draft that was wrong.
    let mut saved_at = 0usize;
    let mut unread = 0usize;
    let mut n_cur = total_prompt as i32;
    let max_pos = context_size as i32;
    let mut generated = 0u32;
    let mut draft_window = MIN_ADAPTIVE_DRAFT_TOKENS;
    let mut wrong_drafts = 0u32;
    let mut without_a_draft = 0usize;
    let mut emitted_tokens: Vec<LlamaToken> = Vec::with_capacity(draft_source.len() + 16);
    let mut pending_utf8: Vec<u8> = Vec::with_capacity(32);
    let mut piece_buf: Vec<u8> = Vec::with_capacity(32);
    let mut source_piece: Vec<u8> = Vec::with_capacity(32);

    while generated < max_tokens && n_cur < max_pos {
        if is_cancelled(cancelled_up_to, request_id) {
            if !saves_states {
                if !active_draft.is_empty() {
                    let _ = ctx.clear_kv_cache_seq(Some(0), Some(n_cur as u32), None);
                }
                *cached = held;
            }
            emit(stdout, &WorkerEvent::Cancelled);
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("request deadline expired".to_owned());
        }

        let n_draft = active_draft.len();
        let mut next_lead: Option<LlamaToken> = None;
        let mut next_cursor: Option<usize> = draft_cursor;
        let mut place = Place::Unknown;
        let mut accepted = 0usize;

        for k in 0..=n_draft {
            let token = sampler.sample(ctx.get_logits_ith(logit_start + k as i32));

            if vocab.is_eog(token) {
                if k < n_draft && !saves_states {
                    rollback_kv(ctx, (n_cur + k as i32) as u32)?;
                }
                next_lead = None;
                break;
            }

            piece_buf.clear();
            vocab.token_to_piece_into(token, &mut piece_buf, false, None);
            pending_utf8.extend_from_slice(&piece_buf);
            if let Some(valid_chunk) = take_valid_utf8_prefix(&mut pending_utf8)
                && !valid_chunk.is_empty()
            {
                emit(stdout, &WorkerEvent::Token { text: valid_chunk });
            }

            emitted_tokens.push(token);
            generated += 1;

            if active_draft.get(k) == Some(&token) {
                held.push(token);
                accepted = k + 1;
                if generated >= max_tokens || n_cur + k as i32 + 1 >= max_pos {
                    if k + 1 < n_draft && !saves_states {
                        rollback_kv(ctx, (n_cur + k as i32 + 1) as u32)?;
                    }
                    next_lead = None;
                    break;
                }
            } else {
                if k < n_draft && saves_states {
                    copy_state(ctx, BEFORE_DRAFT, WRITING)?;
                    unread = held.len() - saved_at;
                } else if k < n_draft {
                    rollback_kv(ctx, (n_cur + k as i32) as u32)?;
                }
                n_cur += k as i32;
                next_cursor = draft_cursor.map(|c| c + k);
                if let Some(&expected) = next_cursor.and_then(|c| draft_source.get(c)) {
                    source_piece.clear();
                    vocab.token_to_piece_into(expected, &mut source_piece, false, None);
                    place = place_after(&piece_buf, &source_piece);
                }
                if generated >= max_tokens || n_cur + 1 >= max_pos {
                    next_lead = None;
                } else {
                    next_lead = Some(token);
                }
                break;
            }
        }

        let Some(lead_token) = next_lead else {
            break;
        };

        if n_draft > 0 {
            draft_window = next_draft_window(draft_window, accepted == n_draft);
            let mostly_right = accepted * 2 >= n_draft;
            wrong_drafts = if mostly_right { 0 } else { wrong_drafts + 1 };
            without_a_draft = tokens_without_a_draft(wrong_drafts);
        } else {
            without_a_draft = without_a_draft.saturating_sub(1);
        }

        if is_cancelled(cancelled_up_to, request_id) {
            if !saves_states {
                *cached = held;
            }
            emit(stdout, &WorkerEvent::Cancelled);
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("request deadline expired".to_owned());
        }

        let space_in_batch = batch_size.saturating_sub(1 + unread);
        let space_in_ctx = (max_pos as usize).saturating_sub((n_cur as usize) + 2);
        let space_in_gen = (max_tokens - generated).saturating_sub(1) as usize;
        let draft_cap = draft_window
            .min(space_in_batch)
            .min(space_in_ctx)
            .min(space_in_gen);
        let (proposed, cursor) = propose_draft(
            &draft_source,
            &emitted_tokens,
            next_cursor,
            draft_cap,
            place,
        );
        draft_cursor = cursor;
        active_draft.clear();
        if !saves_states || (unread <= MOST_READ_AGAIN && without_a_draft == 0) {
            active_draft.extend_from_slice(proposed);
        }

        batch.clear();
        if saves_states && unread == 0 && !active_draft.is_empty() {
            copy_state(ctx, WRITING, BEFORE_DRAFT)?;
            saved_at = held.len();
        }
        for (offset, &token) in held[held.len() - unread..].iter().enumerate() {
            batch
                .add(token, (saved_at + offset) as i32, &[0], false)
                .map_err(|err| format!("failed to queue a token again: {err}"))?;
        }
        batch
            .add(lead_token, n_cur, &[0], true)
            .map_err(|err| format!("failed to queue generated token: {err}"))?;
        held.push(lead_token);
        n_cur += 1;
        logit_start = unread as i32;
        unread = 0;

        for (i, &dtok) in active_draft.iter().enumerate() {
            batch
                .add(dtok, n_cur + i as i32, &[0], true)
                .map_err(|err| format!("failed to queue draft token: {err}"))?;
        }
        ctx.decode(batch)
            .map_err(|err| format!("token decode failed: {err}"))?;
    }
    if !saves_states {
        *cached = held;
    }

    if !pending_utf8.is_empty() {
        let tail = String::from_utf8_lossy(&pending_utf8).into_owned();
        if !tail.is_empty() {
            emit(stdout, &WorkerEvent::Token { text: tail });
        }
    }

    let infer_ms = u32::try_from(started.elapsed().as_millis()).unwrap_or(u32::MAX);
    emit(
        stdout,
        &WorkerEvent::Done {
            infer_ms,
            prompt_tokens: u32::try_from(total_prompt).ok(),
            completion_tokens: Some(generated),
        },
    );
    Ok(())
}

struct FastSampler {
    temperature: f32,
    rng_state: u64,
    candidates: Vec<(i32, f32)>,
}

impl FastSampler {
    fn new(temperature: f32, seed: u64) -> Self {
        Self {
            temperature,
            rng_state: seed,
            candidates: Vec::with_capacity(64),
        }
    }

    fn next_unit_f32(&mut self) -> f32 {
        // SplitMix64 -> uniform [0, 1) with 24-bit mantissa precision.
        self.rng_state = self.rng_state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        ((z >> 40) as f32) * (1.0 / ((1u32 << 24) as f32))
    }

    fn sample(&mut self, logits: &[f32]) -> LlamaToken {
        let mut max_id = 0i32;
        let mut max_val = f32::NEG_INFINITY;
        for (idx, &val) in logits.iter().enumerate() {
            if val > max_val {
                max_val = val;
                max_id = idx as i32;
            }
        }
        if self.temperature <= 0.0 || !max_val.is_finite() {
            return LlamaToken(max_id);
        }

        // Any token with (logit - max_val) / temp < -25 contributes < 1.4e-11 weight.
        let inv_t = 1.0 / self.temperature;
        let cutoff = max_val - 25.0 * self.temperature;
        self.candidates.clear();
        let mut sum = 0.0f32;
        for (idx, &val) in logits.iter().enumerate() {
            if val >= cutoff {
                let w = ((val - max_val) * inv_t).exp();
                sum += w;
                self.candidates.push((idx as i32, w));
            }
        }
        if self.candidates.len() <= 1 || !(sum > 0.0 && sum.is_finite()) {
            let _ = self.next_unit_f32();
            return LlamaToken(max_id);
        }

        let mut target = self.next_unit_f32() * sum;
        for &(id, w) in &self.candidates {
            target -= w;
            if target <= 0.0 {
                return LlamaToken(id);
            }
        }
        LlamaToken(max_id)
    }
}

fn rollback_kv(ctx: &mut LlamaContext<'_>, from_pos: u32) -> Result<(), String> {
    match ctx.clear_kv_cache_seq(Some(0), Some(from_pos), None) {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("failed to roll back KV cache from pos {from_pos}")),
        Err(err) => Err(format!("KV cache rollback error at pos {from_pos}: {err}")),
    }
}

fn extract_transcript_inner(user_prompt: &str) -> &str {
    const OPEN: &str = "<transcript>\n";
    const CLOSE: &str = "\n</transcript>";
    if let Some(rest) = user_prompt.strip_prefix(OPEN)
        && let Some(inner) = rest.strip_suffix(CLOSE)
    {
        return inner;
    }
    user_prompt.trim()
}

/// Where the model is in the transcript once its token was not the transcript's next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// It wrote the next token with more before it (".\n" for a line break after an item it ended),
    /// so the transcript goes on after that token.
    After,
    /// It wrote a mark the transcript does not have there. Unless its token is found elsewhere,
    /// the transcript most likely goes on with the same token.
    Before,
    /// It wrote something in place of the next token, or left words out.
    Unknown,
}

fn place_after(model: &[u8], transcript: &[u8]) -> Place {
    let is_a_mark = |piece: &[u8]| {
        !String::from_utf8_lossy(piece)
            .chars()
            .any(char::is_alphanumeric)
    };
    if writes_with_more(model, transcript) {
        Place::After
    } else if is_a_mark(model) && !is_a_mark(transcript) {
        Place::Before
    } else {
        Place::Unknown
    }
}

/// The next draft: the transcript's tokens from where the model is in it.
fn propose_draft<'a>(
    source: &'a [LlamaToken],
    emitted: &[LlamaToken],
    cursor: Option<usize>,
    max_draft: usize,
    place: Place,
) -> (&'a [LlamaToken], Option<usize>) {
    if source.is_empty() || max_draft == 0 {
        return (&[], cursor);
    }
    if emitted.is_empty() {
        return (&source[..source.len().min(max_draft)], Some(0));
    }

    let last = *emitted.last().expect("emitted non-empty");
    if let Some(c) = cursor
        && c < source.len()
        && (place == Place::After || source[c] == last)
    {
        let start = c + 1;
        let end = (start + max_draft).min(source.len());
        return (&source[start..end], Some(start));
    }

    let hint = cursor.unwrap_or(0).min(source.len());
    let local_start = hint.saturating_sub(12);
    let local_end = (hint + 32).min(source.len());

    // Prefer longer n-gram matches near the current cursor to avoid jumping to repeated words.
    // Cap 1-token resyncs to a shorter draft so false matches on stopwords do not waste lm_head
    // rows across a 64-token window.
    for n in [3usize, 2, 1] {
        if emitted.len() < n {
            continue;
        }
        let needle = &emitted[emitted.len() - n..];
        let cap = if n == 1 {
            max_draft.min(RESYNC_SINGLE_TOKEN_DRAFT_CAP)
        } else {
            max_draft
        };
        if let Some(rel) = find_subslice(&source[local_start..local_end], needle) {
            let start = local_start + rel + n;
            let end = (start + cap).min(source.len());
            return (&source[start..end], Some(start));
        }
        if n >= 2
            && let Some(idx) = find_subslice(source, needle)
        {
            let start = idx + n;
            let end = (start + cap).min(source.len());
            return (&source[start..end], Some(start));
        }
    }

    // The token is nowhere near: it stands for the transcript's next one, or before it.
    let Some(next) = cursor.filter(|&c| c < source.len()) else {
        return (&[], cursor);
    };
    let start = if place == Place::Before {
        next
    } else {
        next + 1
    };
    let end = (start + max_draft.min(MIN_ADAPTIVE_DRAFT_TOKENS)).min(source.len());
    (&source[start..end], Some(start))
}

/// The model's token writes the transcript's token with more before it: ".\n" for "\n".
fn writes_with_more(model: &[u8], transcript: &[u8]) -> bool {
    !transcript.is_empty() && model.len() > transcript.len() && model.ends_with(transcript)
}

fn find_subslice(haystack: &[LlamaToken], needle: &[LlamaToken]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn format_prompt(
    model: &LlamaModel,
    template_raw: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    let mut rendered = try_apply_native_template(model, template_raw, system_prompt, user_prompt)?;
    if let Some(tmpl) = template_raw
        && tmpl.contains("<think>")
        && !rendered.ends_with("</think>\n\n")
    {
        rendered.push_str("<think>\n\n</think>\n\n");
    }
    Ok(rendered)
}

fn try_apply_native_template(
    model: &LlamaModel,
    template_raw: Option<&str>,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, String> {
    if let Some(tmpl) = template_raw {
        if tmpl.contains("<|start_of_role|>") {
            let mut out = String::new();
            if !system_prompt.is_empty() {
                out.push_str("<|start_of_role|>system<|end_of_role|>");
                out.push_str(system_prompt);
                out.push_str("<|end_of_text|>\n");
            }
            out.push_str("<|start_of_role|>user<|end_of_role|>");
            out.push_str(user_prompt);
            out.push_str("<|end_of_text|>\n<|start_of_role|>assistant<|end_of_role|>");
            return Ok(out);
        }
        if tmpl.contains("<|im_start|>") {
            let mut out = String::new();
            if !system_prompt.is_empty() {
                out.push_str("<|im_start|>system\n");
                out.push_str(system_prompt);
                out.push_str("<|im_end|>\n");
            }
            out.push_str("<|im_start|>user\n");
            out.push_str(user_prompt);
            out.push_str("<|im_end|>\n<|im_start|>assistant\n");
            return Ok(out);
        }
    }

    let mut messages = Vec::with_capacity(2);
    if !system_prompt.is_empty() {
        messages.push(
            LlamaChatMessage::new("system".to_owned(), system_prompt.to_owned())
                .map_err(|err| format!("invalid system message: {err}"))?,
        );
    }
    messages.push(
        LlamaChatMessage::new("user".to_owned(), user_prompt.to_owned())
            .map_err(|err| format!("invalid user message: {err}"))?,
    );

    if let Ok(tmpl) = model.chat_template(None)
        && let Ok(rendered) = model.apply_chat_template(&tmpl, &messages, true)
    {
        return Ok(rendered);
    }

    let chatml = LlamaChatTemplate::new("chatml")
        .map_err(|err| format!("failed to construct fallback chatml template: {err}"))?;
    model
        .apply_chat_template(&chatml, &messages, true)
        .map_err(|err| format!("failed to apply chat template: {err}"))
}

fn take_valid_utf8_prefix(buf: &mut Vec<u8>) -> Option<String> {
    if buf.is_empty() {
        return None;
    }
    match std::str::from_utf8(buf) {
        Ok(s) => {
            let owned = s.to_owned();
            buf.clear();
            Some(owned)
        }
        Err(err) => {
            let valid_len = err.valid_up_to();
            if err.error_len().is_some() {
                let owned = String::from_utf8_lossy(buf).into_owned();
                buf.clear();
                Some(owned)
            } else if valid_len > 0 {
                let prefix: Vec<u8> = buf.drain(..valid_len).collect();
                String::from_utf8(prefix).ok()
            } else {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(ids: &[i32]) -> Vec<LlamaToken> {
        ids.iter().map(|&id| LlamaToken::new(id)).collect()
    }

    #[test]
    fn a_token_that_writes_the_transcript_token_with_punctuation_keeps_the_draft_going() {
        // "1 . A B C \n 2 . D E": the model wrote "1 . A B C" and then ".\n" (99), one token
        // for the stop it added and the transcript's line break, so the draft of "\n 2 . D"
        // was rejected at its first token. The transcript goes on after the line break.
        let source = tokens(&[1, 9, 11, 12, 13, 10, 2, 9, 14, 15]);
        let emitted = tokens(&[1, 9, 11, 12, 13, 99]);
        let (draft, cursor) = propose_draft(&source, &emitted, Some(5), 64, Place::After);
        assert_eq!(draft, &source[6..]);
        assert_eq!(cursor, Some(6));
        assert!(writes_with_more(b".\n", b"\n"));
        assert!(!writes_with_more(b"\n", b"\n"));
        assert!(!writes_with_more(b"-", b" second"));
    }

    #[test]
    fn a_token_that_is_not_in_the_transcript_stands_for_the_next_one_or_before_it() {
        let source = tokens(&[1, 2, 3, 4, 5]);
        // "colour" for "color".
        let place = place_after(b" colour", b" color");
        let (draft, cursor) = propose_draft(&source, &tokens(&[1, 99]), Some(1), 64, place);
        assert_eq!((draft, cursor), (&source[2..], Some(2)));
        // A comma the transcript does not have.
        let place = place_after(b",", b" color");
        let (draft, cursor) = propose_draft(&source, &tokens(&[1, 99]), Some(1), 64, place);
        assert_eq!((draft, cursor), (&source[1..], Some(1)));
        // Nothing is left of the transcript.
        let (draft, _) = propose_draft(&source, &tokens(&[5, 99]), Some(5), 64, place);
        assert!(draft.is_empty());
    }

    /// A pass costs a step more for one token over it.
    #[test]
    fn a_draft_and_the_token_before_it_fill_a_step_of_the_gpu() {
        let mut window = next_draft_window(MAX_SPECULATIVE_DRAFT_TOKENS, false);
        for step in [8, 16, 32, 64, 64] {
            assert_eq!(window + 1, step);
            window = next_draft_window(window, true);
        }
        for (prompt, pass) in [(23, 32), (25, 32), (26, 64), (57, 64), (60, 96)] {
            assert_eq!(prompt + first_draft_window(prompt), pass, "{prompt}");
        }
    }
}
