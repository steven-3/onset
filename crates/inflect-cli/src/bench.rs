use crate::dictate::{DeliveryReport, compute_overhead_ms, run_wav_session};
use crate::metrics::{
    LoadAverage, MachineMetadata, ModelFileInfo, ProcessMemSnapshot, bytes_to_mb,
    collect_machine_metadata, current_load_average, sha256_file,
};
use inflect_core::{
    InflectError, ModeId, ModelId, ModelKind, PasteBehavior, PolishBackend, ProviderId,
    ProviderKind, Result, Timings,
};
use inflect_engine::{Engine, HelperPids};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct BenchOptions {
    pub model: Option<ModelId>,
    pub modes: Vec<ModeId>,
    pub repeat: u32,
    pub session: bool,
    pub warm_repeats: Option<u32>,
    pub cold_repeats: u32,
    pub warmup: u32,
    pub exact_per_clip: bool,
}

#[derive(Debug, Clone)]
struct FixtureClip {
    name: String,
    wav_path: Option<PathBuf>,
    expected_text: String,
    reference_tokens: Vec<String>,
    reference_words: u32,
}

#[derive(Debug, Clone)]
struct BenchmarkRowSpec {
    name: String,
    source: String,
    clips: Vec<FixtureClip>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RowMemorySummary {
    pub main_peak_phys_mb: Option<f64>,
    pub main_peak_rss_mb: Option<f64>,
    pub stt_helper_peak_phys_mb: Option<f64>,
    pub stt_helper_peak_rss_mb: Option<f64>,
    pub llm_helper_peak_phys_mb: Option<f64>,
    pub llm_helper_peak_rss_mb: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SingleBenchRun {
    pub clip_name: String,
    pub iteration: u32,
    pub status: String,
    pub error: Option<String>,
    pub delivery: Option<DeliveryReport>,
    pub raw_text: Option<String>,
    pub actual_text: Option<String>,
    pub reference_words: u32,
    pub word_errors: Option<u32>,
    pub wer: Option<f64>,
    pub audio_ms: Option<u32>,
    pub timings: Timings,
    pub overhead_ms: Option<u32>,
    pub main_mem: Option<ProcessMemSnapshot>,
    pub stt_helper_mem: Option<ProcessMemSnapshot>,
    pub llm_helper_mem: Option<ProcessMemSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FixtureBenchResult {
    pub phase: String,
    pub name: String,
    pub source: String,
    pub clip_count: usize,
    pub mode: String,
    pub wav_path: Option<String>,
    pub expected_text: String,
    pub raw_text: Option<String>,
    pub actual_text: Option<String>,
    pub status: String,
    pub error: Option<String>,
    pub repeat: u32,
    pub sample_count: usize,
    pub ok_count: usize,
    pub error_count: usize,
    pub reference_words: u32,
    pub word_errors: Option<u32>,
    pub wer: Option<f64>,
    pub audio_ms: Option<u32>,
    pub timings: Timings,
    pub p95_timings: Timings,
    pub release_to_insert_min_ms: Option<u32>,
    pub release_to_insert_max_ms: Option<u32>,
    pub median_overhead_ms: Option<u32>,
    pub p95_overhead_ms: Option<u32>,
    pub memory: RowMemorySummary,
    pub runs: Vec<SingleBenchRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModeBenchSummary {
    pub phase: String,
    pub mode: String,
    pub total_runs: usize,
    pub completed_runs: usize,
    pub not_implemented_runs: usize,
    pub failed_runs: usize,
    pub overall_wer: Option<f64>,
    pub median_stt_ms: Option<u32>,
    pub p95_stt_ms: Option<u32>,
    pub median_overhead_ms: Option<u32>,
    pub p95_overhead_ms: Option<u32>,
    pub median_polish_ms: Option<u32>,
    pub p95_polish_ms: Option<u32>,
    pub median_deliver_ms: Option<u32>,
    pub p95_deliver_ms: Option<u32>,
    pub median_release_to_insert_ms: Option<u32>,
    pub p95_release_to_insert_ms: Option<u32>,
    pub release_to_insert_min_ms: Option<u32>,
    pub release_to_insert_max_ms: Option<u32>,
    pub memory: RowMemorySummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchSummary {
    pub total_fixtures: usize,
    pub total_clips: usize,
    pub total_runs: usize,
    pub completed_fixtures: usize,
    pub not_implemented_fixtures: usize,
    pub failed_fixtures: usize,
    pub overall_wer: Option<f64>,
    pub median_stt_ms: Option<u32>,
    pub p95_stt_ms: Option<u32>,
    pub median_polish_ms: Option<u32>,
    pub p95_polish_ms: Option<u32>,
    pub median_deliver_ms: Option<u32>,
    pub p95_deliver_ms: Option<u32>,
    pub median_release_to_insert_ms: Option<u32>,
    pub p95_release_to_insert_ms: Option<u32>,
    pub by_mode: Vec<ModeBenchSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchMethodology {
    pub mode: String,
    pub delivery_method: String,
    pub warmup_excluded: u32,
    pub warm_target_samples_per_row: u32,
    pub cold_target_samples_per_row: u32,
    pub includes: Vec<String>,
    pub excludes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchReport {
    pub generated_at_epoch_ms: u64,
    pub session_mode: bool,
    pub inflect_home: String,
    pub models_dir: String,
    pub fixtures_dir: String,
    pub fixture_sources: Vec<String>,
    pub machine: MachineMetadata,
    pub load_avg_start: Option<LoadAverage>,
    pub load_avg_end: Option<LoadAverage>,
    pub model: Option<String>,
    pub model_files: Vec<ModelFileInfo>,
    pub modes: Vec<String>,
    pub repeat: u32,
    pub warm_repeats: u32,
    pub cold_repeats: u32,
    pub methodology: BenchMethodology,
    pub summary: BenchSummary,
    pub fixtures: Vec<FixtureBenchResult>,
}

pub struct WrittenReport {
    pub json_path: PathBuf,
    pub markdown_path: PathBuf,
    pub report: BenchReport,
}

pub fn run_bench(
    engine: &Engine,
    fixture_inputs: &[PathBuf],
    report_dir: &Path,
    opts: &BenchOptions,
) -> Result<WrittenReport> {
    if opts.repeat == 0 {
        return Err(InflectError::Io("--repeat must be at least 1".to_owned()));
    }
    if fixture_inputs.is_empty() {
        return Err(InflectError::Io(
            "at least one fixture directory or manifest must be provided".to_owned(),
        ));
    }

    let warm_repeats = opts.warm_repeats.unwrap_or(opts.repeat);
    if opts.session && warm_repeats == 0 && opts.cold_repeats == 0 {
        return Err(InflectError::Io(
            "in --session mode, at least one of --warm-repeats or --cold-repeats must be >= 1"
                .to_owned(),
        ));
    }

    let machine = collect_machine_metadata();
    let load_avg_start = current_load_average();

    let rows = load_fixture_rows(fixture_inputs, opts.exact_per_clip)?;
    let total_clips: usize = rows.iter().map(|r| r.clips.len()).sum();

    let settings = engine.settings();
    let target_modes: Vec<ModeId> = if opts.modes.is_empty() {
        if settings.modes.is_empty() {
            vec![settings.mode.clone()]
        } else {
            settings.modes.iter().map(|m| m.id.clone()).collect()
        }
    } else {
        opts.modes.clone()
    };

    let model_files = collect_model_files(engine, opts.model.as_ref(), &target_modes)?;
    let active_speech_model_id = opts
        .model
        .clone()
        .or_else(|| settings.speech_model.clone())
        .or_else(|| {
            model_files
                .iter()
                .find(|m| m.kind == "speech")
                .map(|m| ModelId::new(m.id.clone()))
        });

    let results = if opts.session {
        run_session_matrix(
            engine,
            &rows,
            &target_modes,
            opts.model.as_ref(),
            warm_repeats,
            opts.cold_repeats,
            opts.warmup,
            opts.exact_per_clip,
        )?
    } else {
        run_offline_matrix(
            engine,
            &rows,
            &target_modes,
            opts.model.as_ref(),
            opts.repeat,
        )
    };

    let load_avg_end = current_load_average();
    let phases: Vec<&str> = if opts.session {
        let mut p = Vec::new();
        if warm_repeats > 0 {
            p.push("warm");
        }
        if opts.cold_repeats > 0 {
            p.push("cold");
        }
        p
    } else {
        vec!["offline"]
    };

    let summary = summarize(rows.len(), total_clips, &phases, &target_modes, &results);
    let methodology = build_methodology(opts, warm_repeats);

    let fixture_sources: Vec<String> = fixture_inputs
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let fixtures_dir = fixture_sources.join(", ");

    let report = BenchReport {
        generated_at_epoch_ms: epoch_ms(),
        session_mode: opts.session,
        inflect_home: engine.paths().root().display().to_string(),
        models_dir: engine.paths().models_dir().display().to_string(),
        fixtures_dir,
        fixture_sources,
        machine,
        load_avg_start,
        load_avg_end,
        model: active_speech_model_id.map(|m| m.0),
        model_files,
        modes: target_modes.iter().map(|m| m.0.clone()).collect(),
        repeat: opts.repeat,
        warm_repeats: if opts.session {
            warm_repeats
        } else {
            opts.repeat
        },
        cold_repeats: if opts.session { opts.cold_repeats } else { 0 },
        methodology,
        summary,
        fixtures: results,
    };

    fs::create_dir_all(report_dir)?;
    let json_path = report_dir.join("report.json");
    let markdown_path = report_dir.join("report.md");

    let json = serde_json::to_string_pretty(&report)
        .map_err(|err| InflectError::Io(format!("serialize report json: {err}")))?;
    fs::write(&json_path, format!("{json}\n"))?;
    fs::write(&markdown_path, render_markdown(&report))?;

    Ok(WrittenReport {
        json_path,
        markdown_path,
        report,
    })
}

fn build_methodology(opts: &BenchOptions, warm_repeats: u32) -> BenchMethodology {
    build_methodology_for_platform(opts, warm_repeats, cfg!(target_os = "windows"))
}

fn build_methodology_for_platform(
    opts: &BenchOptions,
    warm_repeats: u32,
    is_windows: bool,
) -> BenchMethodology {
    if opts.session {
        if is_windows {
            return BenchMethodology {
                mode: "session (real-time WAV playback through Engine)".to_owned(),
                delivery_method:
                    "clipboard (Win32 clipboard write via PlatformTextInjector with --no-paste)"
                        .to_owned(),
                warmup_excluded: opts.warmup,
                warm_target_samples_per_row: warm_repeats,
                cold_target_samples_per_row: opts.cold_repeats,
                includes: vec![
                    "release_to_insert_ms: wall clock from WAV EOF (AudioSourceExhausted -> simulated key release) through StopCapture, optional cold-load wait, audio VAD silence trim, IPC audio transfer to inflect-stt-worker, STT inference, rules/LLM polish (and IPC to inflect-llm-worker in Professional), FrontApp lookup, and writing text to the Windows clipboard.".to_owned(),
                    "stt_ms: native model inference inside inflect-stt-worker (Transcript.infer_ms).".to_owned(),
                    "overhead_ms: release_to_insert_ms - (stt_ms + polish_ms + deliver_ms), capturing StopCapture join, any remaining cold model-load wait, audio VAD trim, IPC framing transfer, and thread dispatch.".to_owned(),
                    "polish_ms: rules pipeline plus local LLM inference over IPC in Professional mode, output acceptance check, and post-LLM vocabulary matching.".to_owned(),
                    "deliver_ms: FrontApp::current() plus Windows clipboard write.".to_owned(),
                    "memory: Windows K32GetProcessMemoryInfo (working set as rss, private working set or private commit bytes as phys_footprint, peak working set as peak_phys_footprint, page fault count as pageins) and GetProcessIoCounters (ReadTransferCount) for main process, inflect-stt-worker, and inflect-llm-worker.".to_owned(),
                    "WER: case- and punctuation-normalized Levenshtein word edit distance against each fixture reference text.".to_owned(),
                ],
                excludes: vec![
                    "Synthetic Ctrl+V SendInput posting and target-app paste arrival (delivery stops when text is on the clipboard under --no-paste).".to_owned(),
                    "Live microphone WASAPI capture and WH_KEYBOARD_LL global hotkey capture.".to_owned(),
                    "First-ever GPU pipeline compilation (warmup sessions are excluded from warm statistics).".to_owned(),
                    "Clean and Professional modes intentionally remove fillers or rephrase prose, so their WER against verbatim transcripts reflects stylistic edits in addition to STT errors.".to_owned(),
                ],
            };
        }
        BenchMethodology {
            mode: "session (real-time WAV playback through Engine)".to_owned(),
            delivery_method:
                "clipboard (NSPasteboard write via PlatformTextInjector with --no-paste)"
                    .to_owned(),
            warmup_excluded: opts.warmup,
            warm_target_samples_per_row: warm_repeats,
            cold_target_samples_per_row: opts.cold_repeats,
            includes: vec![
                "release_to_insert_ms: wall clock from WAV EOF (AudioSourceExhausted -> simulated key release) through StopCapture, optional cold-load wait, audio VAD silence trim, IPC audio transfer to inflect-stt-worker, STT inference, rules/LLM polish (and IPC to inflect-llm-worker in Professional), FrontApp lookup, and writing text to macOS NSPasteboard.".to_owned(),
                "stt_ms: native model inference inside inflect-stt-worker (Transcript.infer_ms).".to_owned(),
                "overhead_ms: release_to_insert_ms - (stt_ms + polish_ms + deliver_ms), capturing StopCapture join, any remaining cold model-load wait, audio VAD trim, IPC framing transfer, and thread dispatch.".to_owned(),
                "polish_ms: rules pipeline plus local LLM inference over IPC in Professional mode, output acceptance check, and post-LLM vocabulary matching.".to_owned(),
                "deliver_ms: FrontApp::current() plus macOS general pasteboard write.".to_owned(),
                "memory: macOS proc_pid_rusage(RUSAGE_INFO_V4) lifetime peak physical footprint (ri_lifetime_max_phys_footprint) and resident size (ri_resident_size) for main process, inflect-stt-worker, and inflect-llm-worker.".to_owned(),
                "WER: case- and punctuation-normalized Levenshtein word edit distance against each fixture reference text.".to_owned(),
            ],
            excludes: vec![
                "Synthetic Cmd+V keystroke posting and target-app paste arrival (Accessibility permission is not granted on this headless host; delivery stops when text is on the clipboard).".to_owned(),
                "Live microphone CoreAudio capture and CGEventTap global hotkey capture (no microphone or Input Monitoring permission on this host).".to_owned(),
                "First-ever Metal shader compilation (warmed by OS shader cache; warmup sessions are excluded from warm statistics).".to_owned(),
                "Clean and Professional modes intentionally remove fillers or rephrase prose, so their WER against verbatim transcripts reflects stylistic edits in addition to STT errors.".to_owned(),
            ],
        }
    } else {
        BenchMethodology {
            mode: "offline (Engine::transcribe_file)".to_owned(),
            delivery_method: "none (offline transcription and polish only)".to_owned(),
            warmup_excluded: 0,
            warm_target_samples_per_row: opts.repeat,
            cold_target_samples_per_row: 0,
            includes: vec![
                "stt_ms: native STT inference inside inflect-stt-worker (Transcript.infer_ms).".to_owned(),
                "polish_ms: rules and/or LLM polish elapsed time.".to_owned(),
                "WER: case- and punctuation-normalized Levenshtein word edit distance against fixture reference text.".to_owned(),
            ],
            excludes: vec![
                "Real-time audio capture, key-down warm overlap, StopCapture, and text delivery.".to_owned(),
            ],
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_session_matrix(
    engine: &Engine,
    rows: &[BenchmarkRowSpec],
    modes: &[ModeId],
    model: Option<&ModelId>,
    warm_repeats: u32,
    cold_repeats: u32,
    warmup: u32,
    exact_per_clip: bool,
) -> Result<Vec<FixtureBenchResult>> {
    let original_settings = engine.settings();
    let mut bench_settings = original_settings.clone();
    bench_settings.warm.unload_after_idle_secs = None;
    bench_settings.paste = PasteBehavior {
        paste_at_cursor: false,
        restore_clipboard: false,
    };
    if let Some(m) = model {
        bench_settings.speech_model = Some(m.clone());
    }
    engine.update_settings(bench_settings)?;

    let mut results = Vec::new();

    if warm_repeats > 0 {
        for mode_id in modes {
            engine.unload_models()?;
            let mut s = engine.settings();
            s.mode = mode_id.clone();
            engine.update_settings(s)?;

            if let Some(first_wav) = rows
                .iter()
                .flat_map(|r| r.clips.iter())
                .find_map(|c| c.wav_path.as_deref())
            {
                for w in 0..warmup {
                    eprintln!(
                        "[bench warmup {}/{} mode={}] {}",
                        w + 1,
                        warmup,
                        mode_id,
                        first_wav.display()
                    );
                    let _ = run_wav_session(engine, first_wav, Some(mode_id), model, true);
                }
            }

            for row in rows {
                let passes = passes_for_row(row.clips.len(), warm_repeats, exact_per_clip);
                let mut runs = Vec::with_capacity(row.clips.len() * passes as usize);
                let mut iteration = 0u32;

                for _pass in 0..passes {
                    for clip in &row.clips {
                        iteration += 1;
                        let run = execute_session_clip(engine, clip, mode_id, model, iteration);
                        runs.push(run);
                    }
                }

                let row_res = aggregate_row_runs("warm", row, mode_id, passes, runs);
                eprintln!(
                    "[bench warm mode={}] {:18} n={:2} ok={:2} rel_p50={:>4}ms rel_p95={:>4}ms stt={:>4}ms pol={:>4}ms del={:>3}ms wer={}",
                    mode_id,
                    row_res.name,
                    row_res.sample_count,
                    row_res.ok_count,
                    fmt_opt_u32_compact(row_res.timings.release_to_insert_ms),
                    fmt_opt_u32_compact(row_res.p95_timings.release_to_insert_ms),
                    fmt_opt_u32_compact(row_res.timings.stt_ms),
                    fmt_opt_u32_compact(row_res.timings.polish_ms),
                    fmt_opt_u32_compact(row_res.timings.deliver_ms),
                    format_wer(row_res.wer),
                );
                results.push(row_res);
            }
        }
    }

    if cold_repeats > 0 {
        for mode_id in modes {
            let mut s = engine.settings();
            s.mode = mode_id.clone();
            engine.update_settings(s)?;

            for row in rows {
                let passes = passes_for_row(row.clips.len(), cold_repeats, exact_per_clip);
                let mut runs = Vec::with_capacity(row.clips.len() * passes as usize);
                let mut iteration = 0u32;

                for _pass in 0..passes {
                    for clip in &row.clips {
                        iteration += 1;
                        engine.unload_models()?;
                        let pids = engine.helper_pids();
                        if pids != HelperPids::default() {
                            return Err(InflectError::Stt(format!(
                                "helper process still running before cold run: {pids:?}"
                            )));
                        }
                        let run = execute_session_clip(engine, clip, mode_id, model, iteration);
                        runs.push(run);
                    }
                }

                let row_res = aggregate_row_runs("cold", row, mode_id, passes, runs);
                eprintln!(
                    "[bench cold mode={}] {:18} n={:2} ok={:2} rel_p50={:>4}ms rel_p95={:>4}ms stt={:>4}ms pol={:>4}ms del={:>3}ms wer={}",
                    mode_id,
                    row_res.name,
                    row_res.sample_count,
                    row_res.ok_count,
                    fmt_opt_u32_compact(row_res.timings.release_to_insert_ms),
                    fmt_opt_u32_compact(row_res.p95_timings.release_to_insert_ms),
                    fmt_opt_u32_compact(row_res.timings.stt_ms),
                    fmt_opt_u32_compact(row_res.timings.polish_ms),
                    fmt_opt_u32_compact(row_res.timings.deliver_ms),
                    format_wer(row_res.wer),
                );
                results.push(row_res);
            }
        }
    }

    let _ = engine.unload_models();
    let _ = engine.update_settings(original_settings);
    Ok(results)
}

fn execute_session_clip(
    engine: &Engine,
    clip: &FixtureClip,
    mode_id: &ModeId,
    model: Option<&ModelId>,
    iteration: u32,
) -> SingleBenchRun {
    let Some(wav_path) = clip.wav_path.as_deref() else {
        return SingleBenchRun {
            clip_name: clip.name.clone(),
            iteration,
            status: "missing_audio".to_owned(),
            error: Some("missing wav file; run make fixtures".to_owned()),
            delivery: None,
            raw_text: None,
            actual_text: None,
            reference_words: clip.reference_words,
            word_errors: None,
            wer: None,
            audio_ms: None,
            timings: Timings::default(),
            overhead_ms: None,
            main_mem: None,
            stt_helper_mem: None,
            llm_helper_mem: None,
        };
    };

    match run_wav_session(engine, wav_path, Some(mode_id), model, true) {
        Ok(outcome) => {
            let actual_tokens = normalize_words(&outcome.entry.final_text);
            let errors = word_edit_distance(&clip.reference_tokens, &actual_tokens);
            let wer = if clip.reference_tokens.is_empty() {
                None
            } else {
                Some(f64::from(errors) / clip.reference_tokens.len() as f64)
            };
            SingleBenchRun {
                clip_name: clip.name.clone(),
                iteration,
                status: "ok".to_owned(),
                error: None,
                delivery: Some(outcome.delivery),
                raw_text: Some(outcome.entry.raw_text),
                actual_text: Some(outcome.entry.final_text),
                reference_words: clip.reference_words,
                word_errors: Some(errors),
                wer,
                audio_ms: Some(outcome.entry.audio_ms),
                timings: outcome.entry.timings,
                overhead_ms: outcome.overhead_ms,
                main_mem: outcome.main_mem,
                stt_helper_mem: outcome.stt_helper_mem,
                llm_helper_mem: outcome.llm_helper_mem,
            }
        }
        Err(InflectError::NotImplemented(detail)) => SingleBenchRun {
            clip_name: clip.name.clone(),
            iteration,
            status: "not_implemented".to_owned(),
            error: Some(detail),
            delivery: None,
            raw_text: None,
            actual_text: None,
            reference_words: clip.reference_words,
            word_errors: None,
            wer: None,
            audio_ms: None,
            timings: Timings::default(),
            overhead_ms: None,
            main_mem: None,
            stt_helper_mem: None,
            llm_helper_mem: None,
        },
        Err(err) => SingleBenchRun {
            clip_name: clip.name.clone(),
            iteration,
            status: "error".to_owned(),
            error: Some(err.to_string()),
            delivery: None,
            raw_text: None,
            actual_text: None,
            reference_words: clip.reference_words,
            word_errors: None,
            wer: None,
            audio_ms: None,
            timings: Timings::default(),
            overhead_ms: None,
            main_mem: None,
            stt_helper_mem: None,
            llm_helper_mem: None,
        },
    }
}

fn run_offline_matrix(
    engine: &Engine,
    rows: &[BenchmarkRowSpec],
    modes: &[ModeId],
    model: Option<&ModelId>,
    repeat: u32,
) -> Vec<FixtureBenchResult> {
    let mut results = Vec::with_capacity(rows.len() * modes.len());
    for row in rows {
        for mode_id in modes {
            let mut runs = Vec::with_capacity(row.clips.len() * repeat as usize);
            let mut iteration = 0u32;
            for _pass in 0..repeat {
                for clip in &row.clips {
                    iteration += 1;
                    let Some(wav_path) = clip.wav_path.as_deref() else {
                        runs.push(SingleBenchRun {
                            clip_name: clip.name.clone(),
                            iteration,
                            status: "missing_audio".to_owned(),
                            error: Some("missing wav file; run make fixtures".to_owned()),
                            delivery: None,
                            raw_text: None,
                            actual_text: None,
                            reference_words: clip.reference_words,
                            word_errors: None,
                            wer: None,
                            audio_ms: None,
                            timings: Timings::default(),
                            overhead_ms: None,
                            main_mem: None,
                            stt_helper_mem: None,
                            llm_helper_mem: None,
                        });
                        continue;
                    };

                    match engine.transcribe_file(wav_path, model, Some(mode_id)) {
                        Ok(run) => {
                            let actual_tokens = normalize_words(&run.final_text);
                            let errors = word_edit_distance(&clip.reference_tokens, &actual_tokens);
                            let wer = if clip.reference_tokens.is_empty() {
                                None
                            } else {
                                Some(f64::from(errors) / clip.reference_tokens.len() as f64)
                            };
                            let overhead_ms = compute_overhead_ms(run.timings);
                            runs.push(SingleBenchRun {
                                clip_name: clip.name.clone(),
                                iteration,
                                status: "ok".to_owned(),
                                error: None,
                                delivery: None,
                                raw_text: Some(run.raw_text),
                                actual_text: Some(run.final_text),
                                reference_words: clip.reference_words,
                                word_errors: Some(errors),
                                wer,
                                audio_ms: Some(run.audio_ms),
                                timings: run.timings,
                                overhead_ms,
                                main_mem: None,
                                stt_helper_mem: None,
                                llm_helper_mem: None,
                            });
                        }
                        Err(InflectError::NotImplemented(detail)) => {
                            runs.push(SingleBenchRun {
                                clip_name: clip.name.clone(),
                                iteration,
                                status: "not_implemented".to_owned(),
                                error: Some(detail),
                                delivery: None,
                                raw_text: None,
                                actual_text: None,
                                reference_words: clip.reference_words,
                                word_errors: None,
                                wer: None,
                                audio_ms: None,
                                timings: Timings::default(),
                                overhead_ms: None,
                                main_mem: None,
                                stt_helper_mem: None,
                                llm_helper_mem: None,
                            });
                        }
                        Err(err) => {
                            runs.push(SingleBenchRun {
                                clip_name: clip.name.clone(),
                                iteration,
                                status: "error".to_owned(),
                                error: Some(err.to_string()),
                                delivery: None,
                                raw_text: None,
                                actual_text: None,
                                reference_words: clip.reference_words,
                                word_errors: None,
                                wer: None,
                                audio_ms: None,
                                timings: Timings::default(),
                                overhead_ms: None,
                                main_mem: None,
                                stt_helper_mem: None,
                                llm_helper_mem: None,
                            });
                        }
                    }
                }
            }
            results.push(aggregate_row_runs("offline", row, mode_id, repeat, runs));
        }
    }
    results
}

fn passes_for_row(clip_count: usize, target_samples: u32, exact_per_clip: bool) -> u32 {
    if clip_count == 0 || target_samples == 0 {
        return 0;
    }
    if exact_per_clip {
        return target_samples;
    }
    let clips_u32 = u32::try_from(clip_count).unwrap_or(u32::MAX).max(1);
    target_samples.div_ceil(clips_u32).max(1)
}

fn aggregate_row_runs(
    phase: &str,
    row: &BenchmarkRowSpec,
    mode_id: &ModeId,
    passes: u32,
    runs: Vec<SingleBenchRun>,
) -> FixtureBenchResult {
    let ok_runs: Vec<&SingleBenchRun> = runs.iter().filter(|r| r.status == "ok").collect();
    let ok_count = ok_runs.len();
    let error_count = runs.len().saturating_sub(ok_count);
    let status = if !ok_runs.is_empty() && ok_runs.len() == runs.len() {
        "ok".to_owned()
    } else if runs.iter().all(|r| r.status == "not_implemented") {
        "not_implemented".to_owned()
    } else if runs.iter().all(|r| r.status == "missing_audio") {
        "missing_audio".to_owned()
    } else if !ok_runs.is_empty() {
        "partial_ok".to_owned()
    } else {
        "error".to_owned()
    };

    let first_ok = ok_runs.first().copied();
    let first_err = runs.iter().find_map(|r| r.error.clone());
    let timings = aggregate_timings(ok_runs.iter().map(|r| r.timings), 50);
    let p95_timings = aggregate_timings(ok_runs.iter().map(|r| r.timings), 95);
    let release_vals: Vec<u32> = ok_runs
        .iter()
        .filter_map(|r| r.timings.release_to_insert_ms)
        .collect();
    let release_to_insert_min_ms = release_vals.iter().copied().min();
    let release_to_insert_max_ms = release_vals.iter().copied().max();
    let median_overhead_ms = percentile(ok_runs.iter().filter_map(|r| r.overhead_ms), 50);
    let p95_overhead_ms = percentile(ok_runs.iter().filter_map(|r| r.overhead_ms), 95);

    let total_ref_words_single_pass: u32 = row
        .clips
        .iter()
        .map(|c| c.reference_words)
        .fold(0u32, u32::saturating_add);

    let (word_errors, wer) = if !ok_runs.is_empty() {
        let total_errs: u64 = ok_runs
            .iter()
            .map(|r| u64::from(r.word_errors.unwrap_or(0)))
            .sum();
        let total_refs: u64 = ok_runs.iter().map(|r| u64::from(r.reference_words)).sum();
        let wer = if total_refs > 0 {
            Some(total_errs as f64 / total_refs as f64)
        } else {
            None
        };
        (
            percentile(ok_runs.iter().filter_map(|r| r.word_errors), 50),
            wer,
        )
    } else {
        (None, None)
    };

    let memory = summarize_memory(ok_runs.iter().copied());

    let (wav_path, expected_text) = if row.clips.len() == 1 {
        (
            row.clips[0]
                .wav_path
                .as_ref()
                .map(|p| p.display().to_string()),
            row.clips[0].expected_text.clone(),
        )
    } else {
        (
            None,
            format!(
                "({} clips, {} reference words)",
                row.clips.len(),
                total_ref_words_single_pass
            ),
        )
    };

    FixtureBenchResult {
        phase: phase.to_owned(),
        name: row.name.clone(),
        source: row.source.clone(),
        clip_count: row.clips.len(),
        mode: mode_id.0.clone(),
        wav_path,
        expected_text,
        raw_text: first_ok.and_then(|r| r.raw_text.clone()),
        actual_text: first_ok.and_then(|r| r.actual_text.clone()),
        status,
        error: first_err,
        repeat: passes,
        sample_count: runs.len(),
        ok_count,
        error_count,
        reference_words: total_ref_words_single_pass,
        word_errors,
        wer,
        audio_ms: percentile(ok_runs.iter().filter_map(|r| r.audio_ms), 50),
        timings,
        p95_timings,
        release_to_insert_min_ms,
        release_to_insert_max_ms,
        median_overhead_ms,
        p95_overhead_ms,
        memory,
        runs,
    }
}

fn summarize_memory<'a>(runs: impl Iterator<Item = &'a SingleBenchRun>) -> RowMemorySummary {
    let mut main_phys: Option<u64> = None;
    let mut main_rss: Option<u64> = None;
    let mut stt_phys: Option<u64> = None;
    let mut stt_rss: Option<u64> = None;
    let mut llm_phys: Option<u64> = None;
    let mut llm_rss: Option<u64> = None;

    for run in runs {
        if let Some(m) = run.main_mem {
            main_phys = Some(main_phys.unwrap_or(0).max(m.peak_phys_footprint_bytes));
            main_rss = Some(main_rss.unwrap_or(0).max(m.rss_bytes));
        }
        if let Some(m) = run.stt_helper_mem {
            stt_phys = Some(stt_phys.unwrap_or(0).max(m.peak_phys_footprint_bytes));
            stt_rss = Some(stt_rss.unwrap_or(0).max(m.rss_bytes));
        }
        if let Some(m) = run.llm_helper_mem {
            llm_phys = Some(llm_phys.unwrap_or(0).max(m.peak_phys_footprint_bytes));
            llm_rss = Some(llm_rss.unwrap_or(0).max(m.rss_bytes));
        }
    }

    RowMemorySummary {
        main_peak_phys_mb: main_phys.map(bytes_to_mb),
        main_peak_rss_mb: main_rss.map(bytes_to_mb),
        stt_helper_peak_phys_mb: stt_phys.map(bytes_to_mb),
        stt_helper_peak_rss_mb: stt_rss.map(bytes_to_mb),
        llm_helper_peak_phys_mb: llm_phys.map(bytes_to_mb),
        llm_helper_peak_rss_mb: llm_rss.map(bytes_to_mb),
    }
}

fn collect_model_files(
    engine: &Engine,
    explicit_speech_model: Option<&ModelId>,
    modes: &[ModeId],
) -> Result<Vec<ModelFileInfo>> {
    let installed = engine.installed_models()?;
    let settings = engine.settings();
    let mut out = Vec::new();
    let mut seen_paths = BTreeSet::new();

    let speech_model = if let Some(id) = explicit_speech_model.or(settings.speech_model.as_ref()) {
        installed.iter().find(|m| &m.spec.id == id)
    } else {
        installed
            .iter()
            .find(|m| m.spec.kind == ModelKind::Speech && m.spec.recommended)
    };

    if let Some(m) = speech_model
        && m.path.is_file()
        && seen_paths.insert(m.path.clone())
    {
        let sha256 = sha256_file(&m.path)?;
        out.push(ModelFileInfo {
            id: m.spec.id.0.clone(),
            kind: "speech".to_owned(),
            name: m.spec.name.clone(),
            path: m.path.display().to_string(),
            size_bytes: m.size_bytes,
            sha256,
        });
    }

    let needs_local_llm = modes.iter().any(|mode_id| {
        settings
            .modes
            .iter()
            .find(|m| &m.id == mode_id)
            .is_some_and(
                |m| matches!(&m.polish, PolishBackend::Llm(pid) if pid == &ProviderId::local()),
            )
    });

    if needs_local_llm {
        let configured_local = settings
            .providers
            .iter()
            .find(|p| p.id == ProviderId::local())
            .and_then(|p| match &p.kind {
                ProviderKind::LocalLlama { model } => Some(model),
                _ => None,
            });
        let llm_model = if let Some(id) = configured_local {
            installed.iter().find(|m| &m.spec.id == id)
        } else {
            let llms: Vec<_> = installed
                .iter()
                .filter(|m| m.spec.kind == ModelKind::Llm)
                .collect();
            llms.iter()
                .find(|m| m.spec.recommended)
                .or_else(|| llms.first())
                .copied()
        };
        if let Some(m) = llm_model
            && m.path.is_file()
            && seen_paths.insert(m.path.clone())
        {
            let sha256 = sha256_file(&m.path)?;
            out.push(ModelFileInfo {
                id: m.spec.id.0.clone(),
                kind: "llm".to_owned(),
                name: m.spec.name.clone(),
                path: m.path.display().to_string(),
                size_bytes: m.size_bytes,
                sha256,
            });
        }
    }

    Ok(out)
}

fn load_fixture_rows(inputs: &[PathBuf], exact_per_clip: bool) -> Result<Vec<BenchmarkRowSpec>> {
    let mut rows = Vec::new();
    for input in inputs {
        if input.is_dir() {
            let source = input
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("fixtures")
                .to_owned();
            for stem in discover_fixture_stems(input)? {
                let wav_path = input.join(format!("{stem}.wav"));
                let txt_path = input.join(format!("{stem}.txt"));
                let expected_text = if txt_path.is_file() {
                    fs::read_to_string(&txt_path)?.trim().to_owned()
                } else {
                    String::new()
                };
                let reference_tokens = normalize_words(&expected_text);
                let reference_words = u32::try_from(reference_tokens.len()).unwrap_or(u32::MAX);
                rows.push(BenchmarkRowSpec {
                    name: stem.clone(),
                    source: source.clone(),
                    clips: vec![FixtureClip {
                        name: stem,
                        wav_path: wav_path.is_file().then_some(wav_path),
                        expected_text,
                        reference_tokens,
                        reference_words,
                    }],
                });
            }
        } else if input.is_file() {
            rows.extend(load_manifest_rows(input, exact_per_clip)?);
        } else {
            return Err(InflectError::Io(format!(
                "fixtures path does not exist: {}",
                input.display()
            )));
        }
    }
    Ok(rows)
}

#[derive(Deserialize)]
struct SpikeManifest {
    #[serde(default)]
    duration: BTreeMap<String, SpikeDurationEntry>,
    #[serde(default)]
    synthetic_rates: Vec<SpikeRateEntry>,
    #[serde(default)]
    librispeech: Vec<SpikeLibriEntry>,
    #[serde(default)]
    pause: Option<SpikePauseEntry>,
}

#[derive(Deserialize)]
struct SpikeDurationEntry {
    wav: String,
    reference: String,
}

#[derive(Deserialize)]
struct SpikeRateEntry {
    id: String,
    rate: u32,
    wav: String,
    reference: String,
}

#[derive(Deserialize)]
struct SpikeLibriEntry {
    id: String,
    wav: String,
    reference: String,
}

#[derive(Deserialize)]
struct SpikePauseEntry {
    combined_wav: String,
    combined_text: String,
}

fn load_manifest_rows(manifest_path: &Path, exact_per_clip: bool) -> Result<Vec<BenchmarkRowSpec>> {
    let raw = fs::read_to_string(manifest_path)?;
    let manifest: SpikeManifest = serde_json::from_str(&raw).map_err(|err| {
        InflectError::Io(format!(
            "failed to parse fixture manifest {}: {err}",
            manifest_path.display()
        ))
    })?;
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new("."));
    let mut rows = Vec::new();

    for (name, entry) in manifest.duration {
        let clip = make_clip(
            name.clone(),
            resolve_manifest_path(base_dir, &entry.wav),
            entry.reference,
        );
        rows.push(BenchmarkRowSpec {
            name,
            source: "spike:duration".to_owned(),
            clips: vec![clip],
        });
    }

    if let Some(pause) = manifest.pause {
        let clip = make_clip(
            "pause_12s".to_owned(),
            resolve_manifest_path(base_dir, &pause.combined_wav),
            pause.combined_text,
        );
        rows.push(BenchmarkRowSpec {
            name: "pause_12s".to_owned(),
            source: "spike:pause".to_owned(),
            clips: vec![clip],
        });
    }

    if !manifest.synthetic_rates.is_empty() {
        if exact_per_clip {
            for entry in manifest.synthetic_rates {
                let clip = make_clip(
                    entry.id.clone(),
                    resolve_manifest_path(base_dir, &entry.wav),
                    entry.reference,
                );
                rows.push(BenchmarkRowSpec {
                    name: entry.id,
                    source: format!("spike:rates_{}", entry.rate),
                    clips: vec![clip],
                });
            }
        } else {
            let mut by_rate: BTreeMap<u32, Vec<FixtureClip>> = BTreeMap::new();
            for entry in manifest.synthetic_rates {
                let clip = make_clip(
                    entry.id,
                    resolve_manifest_path(base_dir, &entry.wav),
                    entry.reference,
                );
                by_rate.entry(entry.rate).or_default().push(clip);
            }
            for (rate, clips) in by_rate {
                rows.push(BenchmarkRowSpec {
                    name: format!("rates_{rate}"),
                    source: "spike:rates".to_owned(),
                    clips,
                });
            }
        }
    }

    if !manifest.librispeech.is_empty() {
        if exact_per_clip {
            for entry in manifest.librispeech {
                let clip = make_clip(
                    entry.id.clone(),
                    resolve_manifest_path(base_dir, &entry.wav),
                    entry.reference,
                );
                rows.push(BenchmarkRowSpec {
                    name: format!("libri_{}", entry.id),
                    source: "spike:librispeech".to_owned(),
                    clips: vec![clip],
                });
            }
        } else {
            let clips = manifest
                .librispeech
                .into_iter()
                .map(|entry| {
                    make_clip(
                        entry.id,
                        resolve_manifest_path(base_dir, &entry.wav),
                        entry.reference,
                    )
                })
                .collect();
            rows.push(BenchmarkRowSpec {
                name: "librispeech".to_owned(),
                source: "spike:librispeech".to_owned(),
                clips,
            });
        }
    }

    Ok(rows)
}

fn resolve_manifest_path(base_dir: &Path, wav: &str) -> PathBuf {
    let p = PathBuf::from(wav);
    if p.is_absolute() { p } else { base_dir.join(p) }
}

fn make_clip(name: String, wav_path: PathBuf, reference: String) -> FixtureClip {
    let expected_text = reference.trim().to_owned();
    let reference_tokens = normalize_words(&expected_text);
    let reference_words = u32::try_from(reference_tokens.len()).unwrap_or(u32::MAX);
    FixtureClip {
        name,
        wav_path: wav_path.is_file().then_some(wav_path),
        expected_text,
        reference_tokens,
        reference_words,
    }
}

fn aggregate_timings(iter: impl Iterator<Item = Timings>, pct: u32) -> Timings {
    let all: Vec<Timings> = iter.collect();
    Timings {
        key_down_to_first_sample_ms: percentile(
            all.iter().filter_map(|t| t.key_down_to_first_sample_ms),
            pct,
        ),
        stt_ms: percentile(all.iter().filter_map(|t| t.stt_ms), pct),
        polish_ms: percentile(all.iter().filter_map(|t| t.polish_ms), pct),
        deliver_ms: percentile(all.iter().filter_map(|t| t.deliver_ms), pct),
        release_to_insert_ms: percentile(all.iter().filter_map(|t| t.release_to_insert_ms), pct),
    }
}

fn discover_fixture_stems(dir: &Path) -> Result<Vec<String>> {
    let mut stems = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|s| s.to_str()) else {
            continue;
        };
        if ext != "wav" && ext != "txt" {
            continue;
        }
        if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
            stems.insert(stem.to_owned());
        }
    }
    Ok(stems.into_iter().collect())
}

fn summarize(
    unique_fixtures: usize,
    total_clips: usize,
    phases: &[&str],
    modes: &[ModeId],
    results: &[FixtureBenchResult],
) -> BenchSummary {
    let all_runs: Vec<&SingleBenchRun> = results.iter().flat_map(|f| f.runs.iter()).collect();
    let total_runs = all_runs.len();
    let completed_fixtures = results.iter().filter(|r| r.status == "ok").count();
    let not_implemented_fixtures = results
        .iter()
        .filter(|r| r.status == "not_implemented")
        .count();
    let failed_fixtures = results
        .iter()
        .filter(|r| r.status == "error" || r.status == "missing_audio")
        .count();

    let overall_wer = compute_wer(all_runs.iter().copied());
    let mut by_mode = Vec::new();
    for &phase in phases {
        for mode in modes {
            by_mode.push(summarize_mode(phase, &mode.0, results));
        }
    }

    BenchSummary {
        total_fixtures: unique_fixtures,
        total_clips,
        total_runs,
        completed_fixtures,
        not_implemented_fixtures,
        failed_fixtures,
        overall_wer,
        median_stt_ms: percentile(all_runs.iter().filter_map(|r| r.timings.stt_ms), 50),
        p95_stt_ms: percentile(all_runs.iter().filter_map(|r| r.timings.stt_ms), 95),
        median_polish_ms: percentile(all_runs.iter().filter_map(|r| r.timings.polish_ms), 50),
        p95_polish_ms: percentile(all_runs.iter().filter_map(|r| r.timings.polish_ms), 95),
        median_deliver_ms: percentile(all_runs.iter().filter_map(|r| r.timings.deliver_ms), 50),
        p95_deliver_ms: percentile(all_runs.iter().filter_map(|r| r.timings.deliver_ms), 95),
        median_release_to_insert_ms: percentile(
            all_runs
                .iter()
                .filter_map(|r| r.timings.release_to_insert_ms),
            50,
        ),
        p95_release_to_insert_ms: percentile(
            all_runs
                .iter()
                .filter_map(|r| r.timings.release_to_insert_ms),
            95,
        ),
        by_mode,
    }
}

fn summarize_mode(phase: &str, mode: &str, results: &[FixtureBenchResult]) -> ModeBenchSummary {
    let mode_runs: Vec<&SingleBenchRun> = results
        .iter()
        .filter(|f| f.phase == phase && f.mode == mode)
        .flat_map(|f| f.runs.iter())
        .collect();

    let total_runs = mode_runs.len();
    let completed_runs = mode_runs.iter().filter(|r| r.status == "ok").count();
    let not_implemented_runs = mode_runs
        .iter()
        .filter(|r| r.status == "not_implemented")
        .count();
    let failed_runs = mode_runs
        .iter()
        .filter(|r| r.status == "error" || r.status == "missing_audio")
        .count();
    let ok_runs: Vec<&SingleBenchRun> = mode_runs
        .iter()
        .copied()
        .filter(|r| r.status == "ok")
        .collect();

    let rel_vals: Vec<u32> = ok_runs
        .iter()
        .filter_map(|r| r.timings.release_to_insert_ms)
        .collect();

    ModeBenchSummary {
        phase: phase.to_owned(),
        mode: mode.to_owned(),
        total_runs,
        completed_runs,
        not_implemented_runs,
        failed_runs,
        overall_wer: compute_wer(ok_runs.iter().copied()),
        median_stt_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.stt_ms), 50),
        p95_stt_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.stt_ms), 95),
        median_overhead_ms: percentile(ok_runs.iter().filter_map(|r| r.overhead_ms), 50),
        p95_overhead_ms: percentile(ok_runs.iter().filter_map(|r| r.overhead_ms), 95),
        median_polish_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.polish_ms), 50),
        p95_polish_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.polish_ms), 95),
        median_deliver_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.deliver_ms), 50),
        p95_deliver_ms: percentile(ok_runs.iter().filter_map(|r| r.timings.deliver_ms), 95),
        median_release_to_insert_ms: percentile(rel_vals.iter().copied(), 50),
        p95_release_to_insert_ms: percentile(rel_vals.iter().copied(), 95),
        release_to_insert_min_ms: rel_vals.iter().copied().min(),
        release_to_insert_max_ms: rel_vals.iter().copied().max(),
        memory: summarize_memory(ok_runs.iter().copied()),
    }
}

fn compute_wer<'a>(runs: impl Iterator<Item = &'a SingleBenchRun>) -> Option<f64> {
    let (total_errors, total_ref_words) =
        runs.filter(|r| r.status == "ok")
            .fold((0_u64, 0_u64), |(errs, refs), run| {
                (
                    errs + u64::from(run.word_errors.unwrap_or(0)),
                    refs + u64::from(run.reference_words),
                )
            });
    if total_ref_words > 0 {
        Some(total_errors as f64 / total_ref_words as f64)
    } else {
        None
    }
}

fn percentile(values: impl Iterator<Item = u32>, pct: u32) -> Option<u32> {
    let mut sorted: Vec<u32> = values.collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_unstable();
    let len = sorted.len();
    if pct == 50 {
        let mid = len / 2;
        return if len.is_multiple_of(2) {
            Some(sorted[mid - 1].midpoint(sorted[mid]))
        } else {
            Some(sorted[mid])
        };
    }
    let rank = (usize::try_from(pct).unwrap_or(100) * len).div_ceil(100);
    let idx = rank.saturating_sub(1).min(len - 1);
    Some(sorted[idx])
}

fn normalize_words(text: &str) -> Vec<String> {
    text.replace('-', " ")
        .split_whitespace()
        .map(|token| {
            token
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == '\'')
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|token| !token.is_empty())
        .collect()
}

fn word_edit_distance(reference: &[String], hypothesis: &[String]) -> u32 {
    let rows = reference.len() + 1;
    let cols = hypothesis.len() + 1;
    let mut prev: Vec<usize> = (0..cols).collect();
    let mut curr = vec![0_usize; cols];

    for r in 1..rows {
        curr[0] = r;
        for c in 1..cols {
            let cost = usize::from(reference[r - 1] != hypothesis[c - 1]);
            let deletion = prev[c] + 1;
            let insertion = curr[c - 1] + 1;
            let substitution = prev[c - 1] + cost;
            curr[c] = deletion.min(insertion).min(substitution);
        }
        std::mem::swap(&mut prev, &mut curr);
    }

    u32::try_from(prev[cols - 1]).unwrap_or(u32::MAX)
}

fn render_markdown(report: &BenchReport) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Onset benchmark report\n");

    let _ = writeln!(out, "## Environment\n");
    let mem_gb = report
        .machine
        .total_memory_bytes
        .map(|b| format!("{:.1} GB", b as f64 / (1024.0 * 1024.0 * 1024.0)))
        .unwrap_or_else(|| "unknown".to_owned());
    let _ = writeln!(
        out,
        "- Machine: {} ({}, {} cores, {}, {})",
        report.machine.cpu_brand.as_deref().unwrap_or("unknown CPU"),
        report.machine.arch,
        report.machine.cpu_cores,
        mem_gb,
        report
            .machine
            .os_version
            .as_deref()
            .unwrap_or(&report.machine.os),
    );
    if !report.machine.gpu_adapters.is_empty() {
        let _ = writeln!(out, "- GPU: {}", report.machine.gpu_adapters.join(", "));
    }
    let _ = writeln!(
        out,
        "- Load average (start -> end): {} -> {}",
        format_load(report.load_avg_start),
        format_load(report.load_avg_end),
    );
    let _ = writeln!(out, "- Runner mode: {}", report.methodology.mode);
    let _ = writeln!(out, "- Delivery: {}", report.methodology.delivery_method);
    let _ = writeln!(out, "- Fixture sources: `{}`", report.fixtures_dir);
    let _ = writeln!(out, "- Data directory: `{}`", report.inflect_home);
    let _ = writeln!(out, "- Models directory: `{}`", report.models_dir);
    let _ = writeln!(out, "- Modes: `{}`", report.modes.join(", "));
    let _ = writeln!(
        out,
        "- Sample counts: warm target >= {} per row (warmup excluded: {}), cold target >= {} per row; {} rows ({} clips), {} total runs",
        report.warm_repeats,
        report.methodology.warmup_excluded,
        report.cold_repeats,
        report.summary.total_fixtures,
        report.summary.total_clips,
        report.summary.total_runs,
    );

    if !report.model_files.is_empty() {
        let _ = writeln!(out, "\n## Models\n");
        let _ = writeln!(out, "| Kind | ID | Size (MB) | SHA-256 | Path |");
        let _ = writeln!(out, "| --- | --- | ---: | --- | --- |");
        for m in &report.model_files {
            let _ = writeln!(
                out,
                "| {} | `{}` | {:.1} | `{}` | `{}` |",
                m.kind,
                m.id,
                bytes_to_mb(m.size_bytes),
                m.sha256,
                m.path,
            );
        }
    }

    let _ = writeln!(out, "\n## What each number includes and excludes\n");
    let _ = writeln!(out, "**Includes**");
    for item in &report.methodology.includes {
        let _ = writeln!(out, "- {item}");
    }
    let _ = writeln!(out, "\n**Excludes**");
    for item in &report.methodology.excludes {
        let _ = writeln!(out, "- {item}");
    }

    let _ = writeln!(out, "\n## Per-mode summary\n");
    let _ = writeln!(
        out,
        "| Phase | Mode | Runs | OK | WER (%) | Release->Ready p50/p95 [min..max] (ms) | STT p50/p95 | Overhead p50/p95 | Polish p50/p95 | Deliver p50/p95 | Main Peak Phys/RSS (MB) | STT Peak Phys/RSS (MB) | LLM Peak Phys/RSS (MB) |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );
    for m in &report.summary.by_mode {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            m.phase,
            m.mode,
            m.total_runs,
            m.completed_runs,
            format_wer_cell(m.overall_wer),
            format_pair_range(
                m.median_release_to_insert_ms,
                m.p95_release_to_insert_ms,
                m.release_to_insert_min_ms,
                m.release_to_insert_max_ms,
            ),
            format_pair(m.median_stt_ms, m.p95_stt_ms),
            format_pair(m.median_overhead_ms, m.p95_overhead_ms),
            format_pair(m.median_polish_ms, m.p95_polish_ms),
            format_pair(m.median_deliver_ms, m.p95_deliver_ms),
            format_mem_pair(m.memory.main_peak_phys_mb, m.memory.main_peak_rss_mb),
            format_mem_pair(
                m.memory.stt_helper_peak_phys_mb,
                m.memory.stt_helper_peak_rss_mb
            ),
            format_mem_pair(
                m.memory.llm_helper_peak_phys_mb,
                m.memory.llm_helper_peak_rss_mb
            ),
        );
    }

    let _ = writeln!(out, "\n## Fixture breakdown\n");
    let _ = writeln!(
        out,
        "| Phase | Fixture | Clips | Mode | Status | Samples | Audio (ms) | Release->Ready p50/p95 [min..max] (ms) | STT p50/p95 | Overhead p50/p95 | Polish p50/p95 | Deliver p50/p95 | WER (%) | Main Phys/RSS (MB) | STT Phys/RSS (MB) | LLM Phys/RSS (MB) |"
    );
    let _ = writeln!(
        out,
        "| --- | --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
    );

    for fixture in &report.fixtures {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
            fixture.phase,
            fixture.name,
            fixture.clip_count,
            fixture.mode,
            fixture.status,
            fixture.sample_count,
            format_opt_u32(fixture.audio_ms),
            format_pair_range(
                fixture.timings.release_to_insert_ms,
                fixture.p95_timings.release_to_insert_ms,
                fixture.release_to_insert_min_ms,
                fixture.release_to_insert_max_ms,
            ),
            format_pair(fixture.timings.stt_ms, fixture.p95_timings.stt_ms),
            format_pair(fixture.median_overhead_ms, fixture.p95_overhead_ms),
            format_pair(fixture.timings.polish_ms, fixture.p95_timings.polish_ms),
            format_pair(fixture.timings.deliver_ms, fixture.p95_timings.deliver_ms),
            format_wer_cell(fixture.wer),
            format_mem_pair(
                fixture.memory.main_peak_phys_mb,
                fixture.memory.main_peak_rss_mb
            ),
            format_mem_pair(
                fixture.memory.stt_helper_peak_phys_mb,
                fixture.memory.stt_helper_peak_rss_mb
            ),
            format_mem_pair(
                fixture.memory.llm_helper_peak_phys_mb,
                fixture.memory.llm_helper_peak_rss_mb
            ),
        );
    }

    out
}

fn format_load(load: Option<LoadAverage>) -> String {
    match load {
        Some(l) => format!(
            "{:.2} / {:.2} / {:.2}",
            l.one_min, l.five_min, l.fifteen_min
        ),
        None => "-".to_owned(),
    }
}

fn format_opt_u32(value: Option<u32>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

fn fmt_opt_u32_compact(value: Option<u32>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

fn format_pair(p50: Option<u32>, p95: Option<u32>) -> String {
    match (p50, p95) {
        (Some(a), Some(b)) => format!("{a}/{b}"),
        _ => "-".to_owned(),
    }
}

fn format_pair_range(
    p50: Option<u32>,
    p95: Option<u32>,
    min: Option<u32>,
    max: Option<u32>,
) -> String {
    match (p50, p95, min, max) {
        (Some(a), Some(b), Some(lo), Some(hi)) => format!("{a}/{b} [{lo}..{hi}]"),
        (Some(a), Some(b), _, _) => format!("{a}/{b}"),
        _ => "-".to_owned(),
    }
}

fn format_mem_pair(phys: Option<f64>, rss: Option<f64>) -> String {
    match (phys, rss) {
        (Some(p), Some(r)) => format!("{p:.1}/{r:.1}"),
        (Some(p), None) => format!("{p:.1}/-"),
        (None, Some(r)) => format!("-/{r:.1}"),
        (None, None) => "-".to_owned(),
    }
}

fn format_wer(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{:.2}%", v * 100.0))
}

fn format_wer_cell(value: Option<f64>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{:.2}", v * 100.0))
}

fn epoch_ms() -> u64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_computes_median_and_p95() {
        assert_eq!(percentile(std::iter::empty(), 50), None);
        assert_eq!(
            percentile([10_u32, 20, 30, 40, 50].into_iter(), 50),
            Some(30)
        );
        assert_eq!(percentile([10_u32, 20, 30, 40].into_iter(), 50), Some(25));
        let values: Vec<u32> = (1..=100).collect();
        assert_eq!(percentile(values.iter().copied(), 95), Some(95));
        assert_eq!(percentile([42_u32].into_iter(), 95), Some(42));
    }

    #[test]
    fn word_edit_distance_ignores_case_and_punctuation() {
        let reference = normalize_words("Open NoteSector, and check the crawl errors.");
        let hyp = normalize_words("open notesector and check crawl errors");
        assert_eq!(word_edit_distance(&reference, &hyp), 1);
    }

    #[test]
    fn passes_for_row_reaches_target_samples_across_group_sizes() {
        assert_eq!(passes_for_row(1, 10, false), 10);
        assert_eq!(passes_for_row(8, 10, false), 2);
        assert_eq!(passes_for_row(25, 10, false), 1);
        assert_eq!(passes_for_row(25, 10, true), 10);
        assert_eq!(passes_for_row(1, 3, false), 3);
        assert_eq!(passes_for_row(8, 3, false), 1);
    }

    #[test]
    fn methodology_describes_os_appropriate_memory_and_delivery_mechanisms() {
        let opts = BenchOptions {
            model: None,
            modes: Vec::new(),
            repeat: 1,
            session: true,
            warm_repeats: Some(2),
            cold_repeats: 1,
            warmup: 1,
            exact_per_clip: false,
        };
        let mac = build_methodology_for_platform(&opts, 2, false);
        assert!(mac.delivery_method.contains("NSPasteboard"));
        assert!(mac.includes.iter().any(|s| s.contains("proc_pid_rusage")));

        let win = build_methodology_for_platform(&opts, 2, true);
        assert!(win.delivery_method.contains("Win32 clipboard"));
        assert!(
            win.includes
                .iter()
                .any(|s| s.contains("K32GetProcessMemoryInfo"))
        );
        assert!(
            !win.includes.iter().any(|s| s.contains("NSPasteboard"))
                && !win.includes.iter().any(|s| s.contains("proc_pid_rusage"))
        );
    }
}
