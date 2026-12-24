mod bench;
mod config;
mod dictate;
mod doctor;
mod front_app;
mod listen;
mod metrics;

use clap::{Parser, Subcommand, ValueEnum};
use inflect_core::{
    AppContext, DataPaths, FrontApp, InflectError, ModeId, ModelId, ModelKind, Result, VocabEntry,
    VocabId, VocabSource, WebPage, copy,
};
use inflect_engine::{AUDIO_WAV_ENV, Engine, EngineAdapters};
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "inflect",
    version,
    about = "Headless CLI for Onset dictation core"
)]
struct Cli {
    #[arg(long, global = true, help = "Override models directory")]
    models_dir: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        help = "Read audio from a WAV file at real-time pace instead of the microphone (overrides INFLECT_AUDIO_WAV)"
    )]
    audio_wav: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        value_name = "BUNDLE_ID",
        help = "Treat every dictation as going to this app (a Mac bundle id, Windows AppUserModelID or exe name), to measure the style a rule chooses for it"
    )]
    app: Option<String>,

    #[arg(
        long,
        global = true,
        requires = "app",
        help = "The window title of the --app, for a browser page"
    )]
    app_title: Option<String>,

    #[arg(
        long,
        global = true,
        requires = "app",
        help = "The web address open in the --app, which counts as a browser then"
    )]
    app_address: Option<String>,

    #[arg(
        long,
        global = true,
        requires = "app",
        help = "Report the --app's field as plain text even when the real lookup finds a password field, as it does for every app while a system password dialog is open; for measurements"
    )]
    app_plain_field: bool,

    #[command(subcommand)]
    command: Command,
}

/// Holds the adapter's place while `--app` wraps it.
struct NoFrontApp;

impl FrontApp for NoFrontApp {
    fn current(&self) -> Result<Option<AppContext>> {
        Ok(None)
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliModelKind {
    Speech,
    Llm,
}

impl From<CliModelKind> for ModelKind {
    fn from(value: CliModelKind) -> Self {
        match value {
            CliModelKind::Speech => Self::Speech,
            CliModelKind::Llm => Self::Llm,
        }
    }
}

#[derive(Debug, Subcommand)]
enum Command {
    Transcribe {
        wav: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        mode: Option<String>,
    },
    Dictate {
        #[arg(long, help = "WAV file to feed at real-time speaking pace")]
        wav: Option<PathBuf>,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, help = "Deliver to clipboard only instead of pasting at cursor")]
        no_paste: bool,
    },
    Polish {
        text: String,
        #[arg(long)]
        mode: Option<String>,
        #[arg(long, default_value_t = 1)]
        repeat: u32,
        #[arg(long)]
        timeout_ms: Option<u32>,
    },
    Bench {
        #[arg(required = true, num_args = 1..)]
        fixtures: Vec<PathBuf>,
        #[arg(long)]
        report: PathBuf,
        #[arg(long)]
        model: Option<String>,
        #[arg(long = "mode")]
        modes: Vec<String>,
        #[arg(long, default_value_t = 1)]
        repeat: u32,
        #[arg(
            long,
            help = "Run full real-time dictation sessions instead of offline transcribe_file"
        )]
        session: bool,
        #[arg(
            long,
            help = "Warm samples per row in --session mode (defaults to --repeat)"
        )]
        warm_repeats: Option<u32>,
        #[arg(
            long,
            default_value_t = 1,
            help = "Cold samples per row in --session mode (0 skips cold runs)"
        )]
        cold_repeats: u32,
        #[arg(
            long,
            default_value_t = 1,
            help = "Unmeasured warmup sessions before warm repeats in --session mode"
        )]
        warmup: u32,
        #[arg(
            long,
            help = "Repeat every individual clip N times even in multi-clip manifest groups"
        )]
        exact_per_clip: bool,
    },
    Listen {
        #[arg(long, help = "Also paste the dictated text into the focused app")]
        paste: bool,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        mode: Option<String>,
    },
    Doctor {
        #[arg(long, help = "Print the diagnostics snapshot as JSON")]
        json: bool,
    },
    Models {
        #[command(subcommand)]
        action: ModelsCommand,
    },
    Vocab {
        #[command(subcommand)]
        action: VocabCommand,
    },
    Modes {
        #[command(subcommand)]
        action: ModesCommand,
    },
    Config {
        #[command(subcommand)]
        action: ConfigCommand,
    },
}

#[derive(Debug, Subcommand)]
enum ModelsCommand {
    List,
    Pull {
        model_id: String,
    },
    Add {
        url_or_ref: String,
        #[arg(long, value_enum)]
        kind: Option<CliModelKind>,
    },
    Import {
        path: PathBuf,
        #[arg(long, value_enum)]
        kind: Option<CliModelKind>,
    },
    Rm {
        model_id: String,
    },
    Use {
        model_id: String,
    },
}

#[derive(Debug, Subcommand)]
enum VocabCommand {
    List,
    Add {
        term: String,
        #[arg(long = "heard")]
        heard_as: Vec<String>,
        #[arg(long)]
        id: Option<String>,
    },
    Rm {
        id: String,
    },
}

#[derive(Debug, Subcommand)]
enum ModesCommand {
    List,
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    List,
    Get { key: Option<String> },
    Set { key: String, value: String },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let mut paths = DataPaths::resolve()?;
    if let Some(dir) = cli.models_dir {
        paths = paths.with_models_dir(dir);
    }

    if let Command::Listen { paste, model, mode } = cli.command {
        return listen::run_listen(
            paths,
            paste,
            model.map(ModelId::new),
            mode.map(ModeId::new),
            cli.audio_wav,
        );
    }

    let engine = if cli.audio_wav.is_some() || cli.app.is_some() {
        let mut adapters = EngineAdapters::default_for_paths(&paths);
        if let Some(wav) = cli.audio_wav.as_ref() {
            adapters = adapters.with_audio_wav(wav);
        }
        if let Some(bundle_id) = cli.app.clone() {
            let real = std::mem::replace(&mut adapters.front_app, Box::new(NoFrontApp));
            adapters.front_app = Box::new(front_app::FixedFrontApp {
                real,
                plain_field: cli.app_plain_field,
                app: AppContext {
                    app_name: bundle_id.clone(),
                    bundle_id: Some(bundle_id),
                    window_title: cli.app_title.clone(),
                    is_secure_field: false,
                    secret: None,
                    page: cli
                        .app_address
                        .as_ref()
                        .map(|address| WebPage::from_addresses(true, [address])),
                },
            });
        }
        Engine::with_adapters(paths, adapters)?
    } else {
        Engine::new(paths)?
    };

    let res = match cli.command {
        Command::Transcribe { wav, model, mode } => {
            let model_id = model.map(ModelId::new);
            let mode_id = mode.map(ModeId::new);
            let output = engine.transcribe_file(&wav, model_id.as_ref(), mode_id.as_ref())?;
            println!("{}", output.final_text);
            Ok(())
        }
        Command::Dictate {
            wav,
            mode,
            model,
            no_paste,
        } => {
            let wav_path = wav
                .or(cli.audio_wav)
                .or_else(|| {
                    std::env::var_os(AUDIO_WAV_ENV)
                        .filter(|v| !v.is_empty())
                        .map(PathBuf::from)
                })
                .ok_or_else(|| {
                    InflectError::Io(format!(
                        "missing WAV path: pass --wav <file>, --audio-wav <file>, or set {AUDIO_WAV_ENV}"
                    ))
                })?;
            let outcome = dictate::run_wav_session(
                &engine,
                &wav_path,
                mode.map(ModeId::new).as_ref(),
                model.map(ModelId::new).as_ref(),
                no_paste,
            )?;
            dictate::print_dictation_outcome(&outcome);
            Ok(())
        }
        Command::Polish {
            text,
            mode,
            repeat,
            timeout_ms,
        } => handle_polish(&engine, &text, mode.map(ModeId::new), repeat, timeout_ms),
        Command::Bench {
            fixtures,
            report,
            model,
            modes,
            repeat,
            session,
            warm_repeats,
            cold_repeats,
            warmup,
            exact_per_clip,
        } => {
            let opts = bench::BenchOptions {
                model: model.map(ModelId::new),
                modes: modes.into_iter().map(ModeId::new).collect(),
                repeat,
                session,
                warm_repeats,
                cold_repeats,
                warmup,
                exact_per_clip,
            };
            let written = bench::run_bench(&engine, &fixtures, &report, &opts)?;
            println!(
                "bench processed {} row(s) / {} clip(s) ({} runs): {} and {}",
                written.report.summary.total_fixtures,
                written.report.summary.total_clips,
                written.report.summary.total_runs,
                written.json_path.display(),
                written.markdown_path.display()
            );
            Ok(())
        }
        Command::Doctor { json } => doctor::run_doctor(&engine, json),
        Command::Models { action } => handle_models(&engine, action),
        Command::Vocab { action } => handle_vocab(&engine, action),
        Command::Modes { action } => handle_modes(&engine, action),
        Command::Config { action } => handle_config(&engine, action),
        Command::Listen { .. } => unreachable!("handled above"),
    };

    let _ = engine.shutdown();
    res
}

fn handle_polish(
    engine: &Engine,
    text: &str,
    mode: Option<ModeId>,
    repeat: u32,
    timeout_ms: Option<u32>,
) -> Result<()> {
    if repeat == 0 {
        return Err(InflectError::Io("--repeat must be at least 1".to_owned()));
    }
    let mut runs = Vec::with_capacity(repeat as usize);
    for idx in 0..repeat {
        let run = engine.polish_text(text, mode.as_ref(), timeout_ms)?;
        let backend = if run.used_llm { "llm" } else { "rules" };
        let llm_part = match run.llm_ms {
            Some(ms) => format!("{ms}ms"),
            None => "none".to_owned(),
        };
        let fallback_part = match &run.fallback_reason {
            Some(reason) => format!(" fallback={reason}"),
            None => String::new(),
        };
        if repeat == 1 {
            println!("{}", run.final_text);
            println!(
                "mode={} backend={} rules_ms={} llm_ms={} total_ms={}{}",
                run.mode_id, backend, run.rules_ms, llm_part, run.total_ms, fallback_part
            );
        } else {
            println!(
                "[run {}/{}] mode={} backend={} rules_ms={} llm_ms={} total_ms={}{}",
                idx + 1,
                repeat,
                run.mode_id,
                backend,
                run.rules_ms,
                llm_part,
                run.total_ms,
                fallback_part
            );
            println!("{}", run.final_text);
        }
        runs.push(run);
    }

    if runs.len() > 1 {
        let cold_ms = runs[0].total_ms;
        let mut warm: Vec<u32> = runs[1..].iter().map(|r| r.total_ms).collect();
        warm.sort_unstable();
        let warm_min = warm[0];
        let warm_median = warm[warm.len() / 2];
        let warm_max = warm[warm.len() - 1];
        println!(
            "summary runs={} cold_ms={} warm_min_ms={} warm_median_ms={} warm_max_ms={}",
            runs.len(),
            cold_ms,
            warm_min,
            warm_median,
            warm_max
        );
    }
    Ok(())
}

fn handle_models(engine: &Engine, action: ModelsCommand) -> Result<()> {
    match action {
        ModelsCommand::List => {
            let list = engine.list_models()?;
            let active = engine.settings().speech_model;
            let speech_count = list
                .catalog
                .iter()
                .filter(|m| m.kind == ModelKind::Speech)
                .count();
            let llm_count = list
                .catalog
                .iter()
                .filter(|m| m.kind == ModelKind::Llm)
                .count();
            let speaker_count = list.catalog.len() - speech_count - llm_count;
            println!(
                "catalog: {} model(s) ({} speech, {} llm, {} speaker), installed: {} model(s)",
                list.catalog.len(),
                speech_count,
                llm_count,
                speaker_count,
                list.installed.len()
            );
            for spec in &list.catalog {
                let is_active = active.as_ref() == Some(&spec.id);
                let installed_entry = list.installed.iter().find(|m| m.spec.id == spec.id);
                let marker = if is_active { "*" } else { " " };
                let kind_label = match spec.kind {
                    ModelKind::Speech => "speech",
                    ModelKind::Llm => "llm",
                    ModelKind::Speaker => "speaker",
                };
                let state = if installed_entry.is_some() {
                    "installed"
                } else {
                    "available"
                };
                let rec = if spec.recommended {
                    " [recommended]"
                } else {
                    ""
                };
                println!(
                    "{marker} {:32} {:7} {:10} {}{rec}",
                    spec.id.as_str(),
                    kind_label,
                    state,
                    spec.name
                );
            }
            for item in &list.installed {
                if list.catalog.iter().any(|c| c.id == item.spec.id) {
                    continue;
                }
                let is_active = active.as_ref() == Some(&item.spec.id);
                let marker = if is_active { "*" } else { " " };
                let kind_label = match item.spec.kind {
                    ModelKind::Speech => "speech",
                    ModelKind::Llm => "llm",
                    ModelKind::Speaker => "speaker",
                };
                println!(
                    "{marker} {:32} {:7} {:10} {} ({})",
                    item.spec.id.as_str(),
                    kind_label,
                    "installed",
                    item.spec.name,
                    item.path.display()
                );
            }
            Ok(())
        }
        ModelsCommand::Pull { model_id } => {
            let id = ModelId::new(model_id);
            let list = engine.list_models()?;
            let spec = list.catalog.iter().find(|spec| spec.id == id);
            if let Some(license) = spec.and_then(|spec| copy::model_license(&spec.license)) {
                eprintln!("{} {}: {}", license.about, license.read, license.page);
            }
            let installed = engine.pull_model(&id, &mut |progress| {
                eprintln!(
                    "downloading {}: {:?} ({} / {:?} bytes)",
                    progress.model_id,
                    progress.phase,
                    progress.downloaded_bytes,
                    progress.total_bytes
                );
            })?;
            println!(
                "installed {} at {}",
                installed.spec.id,
                installed.path.display()
            );
            Ok(())
        }
        ModelsCommand::Add { url_or_ref, kind } => {
            let installed = engine.add_huggingface_model(&url_or_ref, kind.map(Into::into))?;
            println!(
                "added {} ({}, {:?}) at {}",
                installed.spec.id,
                installed.spec.name,
                installed.spec.kind,
                installed.path.display()
            );
            Ok(())
        }
        ModelsCommand::Import { path, kind } => {
            let installed = engine.import_local_model(&path, kind.map(Into::into))?;
            println!(
                "imported {} ({}, {:?}) at {}",
                installed.spec.id,
                installed.spec.name,
                installed.spec.kind,
                installed.path.display()
            );
            Ok(())
        }
        ModelsCommand::Rm { model_id } => {
            let id = ModelId::new(model_id);
            engine.delete_model(&id)?;
            println!("removed {id}");
            Ok(())
        }
        ModelsCommand::Use { model_id } => {
            let id = ModelId::new(model_id);
            engine.select_model(&id)?;
            println!("active model: {id}");
            Ok(())
        }
    }
}

fn handle_vocab(engine: &Engine, action: VocabCommand) -> Result<()> {
    match action {
        VocabCommand::List => {
            let entries = engine.list_vocab()?;
            if entries.is_empty() {
                println!("no vocabulary entries");
            } else {
                for entry in entries {
                    let aliases = if entry.heard_as.is_empty() {
                        "-".to_owned()
                    } else {
                        entry.heard_as.join(", ")
                    };
                    println!(
                        "{:24} {:20} heard_as=[{}] source={:?} enabled={} hits={}",
                        entry.id, entry.term, aliases, entry.source, entry.enabled, entry.hits
                    );
                }
            }
            Ok(())
        }
        VocabCommand::Add { term, heard_as, id } => {
            let created = engine.create_vocab(VocabEntry {
                id: VocabId::new(id.unwrap_or_default()),
                term,
                heard_as,
                source: VocabSource::Manual,
                enabled: true,
                hits: 0,
                in_names: Vec::new(),
            })?;
            println!("added {} ({})", created.id, created.term);
            Ok(())
        }
        VocabCommand::Rm { id } => {
            let removed = engine.delete_vocab(&VocabId::new(&id))?;
            if !removed {
                return Err(InflectError::Io(format!(
                    "vocabulary entry not found: {id}"
                )));
            }
            println!("removed {id}");
            Ok(())
        }
    }
}

fn handle_modes(engine: &Engine, action: ModesCommand) -> Result<()> {
    match action {
        ModesCommand::List => {
            let active = engine.settings().mode;
            for mode in engine.list_modes() {
                let marker = if mode.id == active { "*" } else { " " };
                println!(
                    "{marker} {:16} {:16} kind={:?} polish={:?}",
                    mode.id, mode.name, mode.kind, mode.polish
                );
            }
            Ok(())
        }
    }
}

fn handle_config(engine: &Engine, action: ConfigCommand) -> Result<()> {
    match action {
        ConfigCommand::List => {
            let settings = engine.settings();
            println!("{}", config::config_list(&settings));
            Ok(())
        }
        ConfigCommand::Get { key } => {
            let settings = engine.settings();
            let value = config::config_get(&settings, key.as_deref())?;
            println!("{value}");
            Ok(())
        }
        ConfigCommand::Set { key, value } => {
            let mut settings = engine.settings();
            let updated = config::config_set(&mut settings, &key, &value)?;
            engine.update_settings(settings)?;
            println!("{key}={updated}");
            Ok(())
        }
    }
}
