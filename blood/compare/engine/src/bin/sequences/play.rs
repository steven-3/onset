// Plays a script on one engine. Included twice in `main.rs`, with the `Engine` of each language.

use crate::act::{self, Act};
use crate::stage::{Ear, Stage, entry_text};
use inflect_core::*;
use rust_engine::{HistoryQuery, LogMode};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long nothing may happen before the next act.
const QUIET: Duration = Duration::from_millis(60);
/// The same once something slow was asked for, which the engine waits for up to its limit for a rewrite.
const LONG: Duration = Duration::from_millis(900);

fn settle(engine: &Engine, stage: &Stage) {
    let from = Instant::now();
    let mut quiet = QUIET;
    loop {
        let before = stage.state().moves;
        let _ = engine.status();
        std::thread::sleep(quiet);
        // A rewrite ends at its limit, whoever was asked and when.
        let is_writing = quiet == QUIET && engine.status() == EngineStatus::Polishing;
        let mut state = stage.state();
        quiet = if std::mem::take(&mut state.waits) > 0 || is_writing { LONG } else { QUIET };
        if state.moves == before && quiet == QUIET {
            return;
        }
        assert!(from.elapsed() < Duration::from_secs(40), "the engine does not come to rest");
    }
}

/// Everybody may read and write what is in `folder`, or nobody may write.
fn lock(folder: &Path, is_locked: bool) {
    let set = |path: &Path, mode| {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode));
    };
    if !is_locked {
        set(folder, 0o700);
    }
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if file.path().is_file() {
            set(&file.path(), if is_locked { 0o400 } else { 0o600 });
        }
    }
    if is_locked {
        set(folder, 0o500);
    }
}

fn voice(samples: usize, loudness: f32) -> Vec<f32> {
    (0..samples).map(|i| (i as f32 / 16_000.0 * 440.0 * std::f32::consts::TAU).sin() * loudness).collect()
}

/// What the engine did with `acts`, by kind.
pub fn play(acts: &[Act], folder: &Path) -> BTreeMap<&'static str, Vec<String>> {
    let paths = DataPaths::from_root(folder);
    let stage = Stage::new();
    let engine = Engine::with_adapters_and_log_mode(paths.clone(), stage.adapters(), LogMode::File).unwrap();
    engine.set_observer(Some(Arc::new(Ear(stage.clone()))));
    let mut answers = Vec::new();
    answers.push(format!("{:?}", engine.start()));
    let chosen = Settings {
         speech_model: Some(ModelId::new(act::MODELS[0])), llm_timeout_ms: 400,
        ..engine.settings() };
    answers.push(format!("{:?}", engine.update_settings(chosen)));
    settle(&engine, &stage);
    let (mut now, mut said, mut spoken) = (1_000u64, 0usize, String::new());
    for (at, act) in acts.iter().enumerate() {
        now += 700;
        for kind in stage.state().seen.values_mut() {
            kind.push(format!("--- {at}"));
        }
        stage.set(|s| act::stage_change(act, s));
        let answer = match act {
            Act::Key(kind) => {
                if *kind == HotkeyEventKind::DoubleTap {
                    now -= 500;
                }
                stage.press(*kind, now);
                if *kind == HotkeyEventKind::TalkDown {
                    // A modifier alone counts once it was held for 200 ms.
                    std::thread::sleep(Duration::from_millis(260));
                }
                String::new()
            }
            Act::TouchTalk(end) => {
                stage.press(HotkeyEventKind::TalkDown, now);
                // Whether the end comes before or after the engine warms up its models is chance otherwise.
                let _ = engine.status();
                stage.press(*end, now);
                std::thread::sleep(Duration::from_millis(260));
                String::new()
            }
            Act::Say { text, samples } => {
                said += 1;
                spoken = (*text).to_owned();
                let loudness = 0.2 + 0.004 * (said % 150) as f32;
                stage.set(|s| {
                    s.said.push((loudness, (*text).to_owned()));
                    s.live = LiveText::default();
                    s.chunks.push_back(voice(*samples, loudness));
                });
                String::new()
            }
            Act::Silence { samples } => {
                stage.set(|s| s.chunks.push_back(vec![0.0; *samples]));
                String::new()
            }
            Act::Show { is_settled } => {
                stage.set(|s| {
                    s.live.revision += 1;
                    s.live.shown = Some(spoken.clone());
                    s.live.settled = is_settled.then(|| spoken.clone());
                });
                String::new()
            }
            Act::App { which, is_told: true } => {
                let app = act::app_of(*which);
                engine.app_in_front(app.bundle_id, app.app_name);
                String::new()
            }
            Act::Wakes(_) => format!("{:?}", engine.ensure_hotkey_active()),
            Act::Memory(pressure) => {
                stage.memory_is(*pressure);
                String::new()
            }
            Act::Setting(which) => {
                let mut settings = engine.settings();
                act::change(&mut settings, *which);
                format!("{:?}", engine.update_settings(settings))
            }
            Act::Begin => format!("{:?}", engine.begin_dictation(RecordingTrigger::HandsFree)),
            Act::End => format!("{:?}", engine.end_dictation()),
            Act::Cancel => format!("{:?}", engine.cancel_dictation()),
            Act::LoadModel if stage.state().load == crate::stage::Outcome::Good => format!("{:?}", engine.load_speech_model()),
            // It waits for a pass that has the recognizer, and a slow one never ends here.
            Act::UnloadModels if !stage.state().is_hearing_slow => format!("{:?}", engine.unload_models()),
            Act::SelectModel(which) => format!("{:?}", engine.select_model(&ModelId::new(act::MODELS[*which]))),
            Act::DeleteModel(which) => format!("{:?}", engine.delete_model(&ModelId::new(act::MODELS[*which]))),
            Act::Learn(which) => {
                let (term, heard) = [("Notesector", "note sector"), ("Rivers", "reverse"), ("Notesector", "notes hector")][*which];
                let entry = VocabEntry {
                    id: VocabId::new(format!("v{which}")),
                    term: term.to_owned(),
                    heard_as: vec![heard.to_owned()],
                    source: VocabSource::Manual,
                    enabled: true,
                    hits: 0,
                    in_names: Vec::new(),
                };
                format!("{:?}", engine.create_vocab(entry).map(|it| it.term))
            }
            Act::Forget => match engine.list_vocab() {
                Ok(all) if !all.is_empty() => format!("{:?}", engine.delete_vocab(&all[0].id)),
                other => format!("{other:?}"),
            },
            Act::DeleteEntry(which) => match engine.history() {
                Ok(all) if all.len() > *which => format!("{:?}", engine.delete_history_entry(&all[*which].id)),
                other => format!("{:?}", other.map(|all| all.len())),
            },
            Act::ClearHistory => format!("{:?}", engine.clear_history()),
            Act::Correct => match engine.history() {
                Ok(all) if !all.is_empty() => {
                    let edited = all[0].final_text.replace("notesector", "Notesector").replace("Sam", "Samira");
                    format!("{:?}", engine.learn_from_correction(&all[0].id, &edited).map(|it| it.map(|it| (it.term, it.heard_as))))
                }
                other => format!("{:?}", other.map(|all| all.len())),
            },
            Act::Download(which) => format!("{:?}", engine.start_model_download(&ModelId::new(act::MODELS[*which]))),
            Act::CancelDownload(which) => format!("{:?}", engine.cancel_model_download(&ModelId::new(act::MODELS[*which]))),
            Act::DiskIsFull(is_so) => {
                lock(folder, *is_so);
                String::new()
            }
            Act::Polish(which) if !stage.state().is_writing_slow => {
                let run = engine.polish_text(act::polished(*which), None, Some(2_000));
                format!("{:?}", run.map(|it| (it.final_text, it.used_llm, it.fallback_reason, it.model_text)))
            }
            Act::Ask if !stage.state().is_writing_slow => {
                let mut parts = Vec::new();
                let answer = engine.answer("Be short.", "How deep is the harbour?", &mut |text| parts.push(text.to_owned()));
                format!("{parts:?} {answer:?}")
            }
            Act::StopIfNothingWaits => {
                // The app quits when it may. Here it goes on.
                let went = engine.stop_if_nothing_waits();
                format!("{went:?} {:?}", engine.start())
            }
            Act::Wait => {
                std::thread::sleep(Duration::from_millis(700));
                String::new()
            }
            _ => String::new(),
        };
        settle(&engine, &stage);
        answers.push(format!("{at} {act:?}: {answer} -> {:?} loaded={}", engine.status(), engine.is_model_loaded()));
    }
    lock(folder, false);
    // Everything that was slow answers now, and what was cancelled is still kept. The looks come first, as
    // either engine writes on without one that ends together with the recognizer.
    stage.set(|s| s.is_looking_slow = false);
    settle(&engine, &stage);
    stage.set(|s| {
        s.is_hearing_slow = false;
        s.is_writing_slow = false;
        s.is_pasting_slow = false;
        s.is_pull_slow = false;
        s.hears = crate::stage::Outcome::Good;
        s.load = crate::stage::Outcome::Good;
    });
    for kind in stage.state().seen.values_mut() {
        kind.push("--- end".to_owned());
    }
    settle(&engine, &stage);
    answers.push(format!("{:?}", engine.cancel_dictation()));
    settle(&engine, &stage);
    let kept = engine.query_history(&HistoryQuery::default());
    let history = kept.map(|all| all.iter().map(entry_text).collect()).unwrap_or_else(|error| vec![format!("{error:?}")]);
    let vocabulary = format!("{:?}", engine.list_vocab().map(|all| all.into_iter().map(|it| (it.term, it.heard_as, it.enabled, it.hits)).collect::<Vec<_>>()));
    let snapshot = engine.diagnostics();
    let last = snapshot.last_dictation.map(|it| (it.outcome, it.audio_ms, it.char_count, it.delivery, it.error_reason));
    answers.push(format!("{:?} {:?} {last:?}", snapshot.hotkey, snapshot.speech_model_loaded));
    stage.end();
    engine.shutdown().unwrap();
    let mut seen = std::mem::take(&mut stage.state().seen);
    // The Rust engine lets go of the microphone and the model twice when it quits.
    for kind in ["microphone", "recognizer", "writer unloads"] {
        if let Some(lines) = seen.get_mut(kind) {
            let at = lines.iter().rposition(|line| line == "--- end").unwrap_or(0);
            let mut last = lines.split_off(at);
            last.dedup();
            lines.append(&mut last);
        }
    }
    seen.insert("answers", answers);
    seen.insert("history", history);
    seen.insert("vocabulary", vec![vocabulary]);
    seen.insert("settings file", vec![std::fs::read_to_string(paths.settings_path()).unwrap_or_default()]);
    let log = std::fs::read_to_string(paths.log_path()).unwrap_or_default();
    // A look at the field writes its line from a thread of its own.
    let (mut looks, log): (Vec<String>, Vec<String>) =
        log.lines().map(crate::log_line).partition(|line| line.contains("event=dictation.field "));
    looks.sort();
    seen.insert("log of looks", looks);
    seen.insert("log", log);
    drop(engine);
    // Two threads can wait for a recognizer that is busy, and either gets it first. One whose
    // dictation is over by then opens a stream and drops it.
    if let Some(lines) = seen.get_mut("recognizer") {
        while let Some(at) = lines.windows(2).position(|two| two[0].starts_with("stream ") && two[1] == "drop the stream") {
            lines.drain(at..at + 2);
        }
    }
    let own = folder.to_string_lossy().into_owned();
    for line in seen.values_mut().flatten() {
        *line = crate::without_chance(&line.replace(&own, "DIR"));
    }
    seen
}
