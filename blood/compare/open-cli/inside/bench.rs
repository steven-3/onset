/// One run of a clip, before anything is counted.
#[derive(Serialize, Deserialize)]
pub struct Said {
    pub status: String,
    pub raw: String,
    pub text: String,
    pub audio_ms: u32,
    pub timings: Timings,
    pub main: Option<ProcessMemSnapshot>,
    pub stt: Option<ProcessMemSnapshot>,
    pub llm: Option<ProcessMemSnapshot>,
}

#[derive(Serialize, Deserialize)]
pub struct Row {
    pub name: String,
    pub source: String,
    pub clips: Vec<Clip>,
}

#[derive(Serialize, Deserialize)]
pub struct Clip {
    pub name: String,
    pub wav: Option<String>,
    pub text: String,
}

#[derive(Serialize)]
pub struct Pages {
    json: String,
    page: String,
}

#[derive(Serialize, Deserialize)]
pub struct Play {
    pub rows: Vec<Row>,
    pub modes: Vec<String>,
    /// By phase, mode and row, as many as the passes ask for.
    pub said: Vec<Said>,
    pub repeat: u32,
    pub session: bool,
    pub warm_repeats: u32,
    pub cold_repeats: u32,
    pub warmup: u32,
    pub exact_per_clip: bool,
    pub load: Option<LoadAverage>,
    pub machine: MachineMetadata,
    pub model: Option<String>,
    pub model_files: Vec<ModelFileInfo>,
    pub folders: Vec<String>,
    pub at: u64,
}

/// The report as JSON and as a page.
pub fn report(play: &Play) -> Pages {
    let rows: Vec<BenchmarkRowSpec> = play
        .rows
        .iter()
        .map(|row| BenchmarkRowSpec {
            name: row.name.clone(),
            source: row.source.clone(),
            clips: row.clips.iter().map(|Clip { name, wav, text }| FixtureClip { wav_path: wav.clone().map(PathBuf::from), ..make_clip(name.clone(), PathBuf::new(), text.clone()) }).collect(),
        })
        .collect();
    let modes: Vec<ModeId> = play.modes.iter().cloned().map(ModeId::new).collect();
    let phases: Vec<(&str, u32)> = if play.session { vec![("warm", play.warm_repeats), ("cold", play.cold_repeats)] } else { vec![("offline", play.repeat)] };
    let phases: Vec<(&str, u32)> = phases.into_iter().filter(|(_, times)| *times > 0).collect();
    let mut said = play.said.iter().cycle();
    let mut results = Vec::new();
    for (phase, times) in &phases {
        for mode in &modes {
            for row in &rows {
                let passes = if play.session { passes_for_row(row.clips.len(), *times, play.exact_per_clip) } else { *times };
                let runs = numbered_runs(row, passes)
                    .map(|(iteration, clip)| {
                        let it = said.next().unwrap();
                        if clip.wav_path.is_none() {
                            return SingleBenchRun::missing_audio(clip, iteration);
                        }
                        if it.status != "ok" {
                            return SingleBenchRun::failed(clip, iteration, "error", it.text.clone());
                        }
                        SingleBenchRun {
                            delivery: play.session.then(|| DeliveryReport { method: "clipboard".to_owned(), detail: it.raw.clone() }),
                            main_mem: it.main,
                            stt_helper_mem: it.stt,
                            llm_helper_mem: it.llm,
                            ..SingleBenchRun::wrote(clip, iteration, it.raw.clone(), it.text.clone(), it.audio_ms, it.timings)
                        }
                    })
                    .collect();
                results.push(aggregate_row_runs(phase, row, mode, passes, runs));
            }
        }
    }
    let names: Vec<&str> = phases.iter().map(|(phase, _)| *phase).collect();
    let options = BenchOptions {
        model: None,
        modes: modes.clone(),
        repeat: play.repeat,
        session: play.session,
        warm_repeats: Some(play.warm_repeats),
        cold_repeats: play.cold_repeats,
        warmup: play.warmup,
        exact_per_clip: play.exact_per_clip,
    };
    let report = BenchReport {
        generated_at_epoch_ms: play.at,
        session_mode: play.session,
        inflect_home: "/home".to_owned(),
        models_dir: "/home/models".to_owned(),
        fixtures_dir: play.folders.join(", "),
        fixture_sources: play.folders.clone(),
        machine: play.machine.clone(),
        load_avg_start: play.load,
        load_avg_end: play.load,
        model: play.model.clone(),
        model_files: play.model_files.clone(),
        modes: play.modes.clone(),
        repeat: play.repeat,
        warm_repeats: play.warm_repeats,
        cold_repeats: play.cold_repeats,
        methodology: build_methodology(&options, play.warm_repeats),
        summary: summarize(rows.len(), rows.iter().map(|row| row.clips.len()).sum(), &names, &modes, &results),
        fixtures: results,
    };
    Pages { json: serde_json::to_string_pretty(&report).unwrap(), page: render_markdown(&report) }
}

/// What a run would play: each row with its clips and their words.
pub fn rows(inputs: &[String], exact_per_clip: bool) -> Result<Vec<serde_json::Value>> {
    let inputs: Vec<PathBuf> = inputs.iter().map(PathBuf::from).collect();
    let rows = load_fixture_rows(&inputs, exact_per_clip)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let clips: Vec<_> = row
                .clips
                .into_iter()
                .map(|it| serde_json::json!({ "name": it.name, "wav_path": it.wav_path, "expected_text": it.expected_text, "reference_tokens": it.reference_tokens, "reference_words": it.reference_words }))
                .collect();
            serde_json::json!({ "name": row.name, "source": row.source, "clips": clips })
        })
        .collect())
}

pub fn words(text: &str) -> Vec<String> {
    normalize_words(text)
}

pub fn errors(right: &[String], said: &[String]) -> u32 {
    word_edit_distance(right, said)
}
