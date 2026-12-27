use std::collections::BTreeMap;

/// The command and what was given for it, by the names that Blood has for them, or what is printed instead.
pub type Read = std::result::Result<(String, BTreeMap<String, Vec<String>>), (String, bool, i32)>;

pub fn read(words: &[String]) -> Read {
    let cli = Cli::try_parse_from(std::iter::once("inflect").chain(words.iter().map(String::as_str)))
        .map_err(|error| (error.render().to_string(), error.use_stderr(), error.exit_code()))?;
    let mut given = BTreeMap::new();
    let mut one = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            given.insert(name.to_owned(), vec![value]);
        }
    };
    let path = |path: PathBuf| path.to_string_lossy().into_owned();
    let flag = |is_on: bool| is_on.then(String::new);
    one("--models-dir", cli.models_dir.map(path));
    one("--audio-wav", cli.audio_wav.map(path));
    one("--app", cli.app);
    one("--app-title", cli.app_title);
    one("--app-address", cli.app_address);
    one("--app-plain-field", flag(cli.app_plain_field));
    let kind = |kind: CliModelKind| match kind {
        CliModelKind::Speech => "speech".to_owned(),
        CliModelKind::Llm => "llm".to_owned(),
    };
    let mut many = Vec::new();
    let command = match cli.command {
        Command::Transcribe { wav, model, mode } => {
            one("<WAV>", Some(path(wav)));
            one("--model", model);
            one("--mode", mode);
            "transcribe"
        }
        Command::Dictate { wav, mode, model, no_paste } => {
            one("--wav", wav.map(path));
            one("--model", model);
            one("--mode", mode);
            one("--no-paste", flag(no_paste));
            "dictate"
        }
        Command::Polish { text, mode, repeat, timeout_ms } => {
            one("<TEXT>", Some(text));
            one("--mode", mode);
            one("--repeat", Some(repeat.to_string()));
            one("--timeout-ms", timeout_ms.map(|it| it.to_string()));
            "polish"
        }
        Command::Bench { fixtures, report, model, modes, repeat, session, warm_repeats, cold_repeats, warmup, exact_per_clip } => {
            many.push(("<FIXTURES>", fixtures.into_iter().map(path).collect()));
            many.push(("--mode", modes));
            one("--report", Some(path(report)));
            one("--model", model);
            one("--repeat", Some(repeat.to_string()));
            one("--session", flag(session));
            one("--warm-repeats", warm_repeats.map(|it| it.to_string()));
            one("--cold-repeats", Some(cold_repeats.to_string()));
            one("--warmup", Some(warmup.to_string()));
            one("--exact-per-clip", flag(exact_per_clip));
            "bench"
        }
        Command::Listen { paste, model, mode } => {
            one("--paste", flag(paste));
            one("--model", model);
            one("--mode", mode);
            "listen"
        }
        Command::Doctor { json } => {
            one("--json", flag(json));
            "doctor"
        }
        Command::Models { action } => match action {
            ModelsCommand::List => "models list",
            ModelsCommand::Pull { model_id } => {
                one("<MODEL_ID>", Some(model_id));
                "models pull"
            }
            ModelsCommand::Add { url_or_ref, kind: it } => {
                one("<URL_OR_REF>", Some(url_or_ref));
                one("--kind", it.map(kind));
                "models add"
            }
            ModelsCommand::Import { path: it, kind: of } => {
                one("<PATH>", Some(path(it)));
                one("--kind", of.map(kind));
                "models import"
            }
            ModelsCommand::Rm { model_id } => {
                one("<MODEL_ID>", Some(model_id));
                "models rm"
            }
            ModelsCommand::Use { model_id } => {
                one("<MODEL_ID>", Some(model_id));
                "models use"
            }
        },
        Command::Vocab { action } => match action {
            VocabCommand::List => "vocab list",
            VocabCommand::Add { term, heard_as, id } => {
                one("<TERM>", Some(term));
                many.push(("--heard", heard_as));
                one("--id", id);
                "vocab add"
            }
            VocabCommand::Rm { id } => {
                one("<ID>", Some(id));
                "vocab rm"
            }
        },
        Command::Modes { action: ModesCommand::List } => "modes list",
        Command::Config { action } => match action {
            ConfigCommand::List => "config list",
            ConfigCommand::Get { key } => {
                one("<KEY>", key);
                "config get"
            }
            ConfigCommand::Set { key, value } => {
                one("<KEY>", Some(key));
                one("<VALUE>", Some(value));
                "config set"
            }
        },
    };
    for (name, values) in many {
        if !values.is_empty() {
            given.insert(name.to_owned(), values);
        }
    }
    Ok((command.to_owned(), given))
}
