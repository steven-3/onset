use crate::metrics::{ProcessMemSnapshot, mem_for_pid, self_mem};
use inflect_core::{
    AudioLevel, DownloadProgress, EngineObserver, EngineStatus, HistoryEntry, InflectError, ModeId,
    ModelId, PasteBehavior, PermissionKind, PermissionState, RecordingTrigger, Result, Timings,
};
use inflect_engine::Engine;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const SESSION_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeliveryReport {
    pub method: String,
    pub detail: String,
}

#[derive(Debug, Clone)]
pub struct DictationSessionOutcome {
    pub entry: HistoryEntry,
    pub delivery: DeliveryReport,
    pub overhead_ms: Option<u32>,
    pub main_mem: Option<ProcessMemSnapshot>,
    pub stt_helper_mem: Option<ProcessMemSnapshot>,
    pub llm_helper_mem: Option<ProcessMemSnapshot>,
}

#[derive(Default)]
struct SessionWatchState {
    saw_active: bool,
    in_delivering: bool,
    finished: Option<HistoryEntry>,
    delivery_fallback: Option<String>,
    last_error: Option<InflectError>,
    done: bool,
}

struct SessionObserver {
    state: Mutex<SessionWatchState>,
    cvar: Condvar,
}

impl SessionObserver {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(SessionWatchState::default()),
            cvar: Condvar::new(),
        })
    }

    fn wait_done(
        &self,
        timeout: Duration,
    ) -> Result<(Option<HistoryEntry>, Option<String>, Option<InflectError>)> {
        let deadline = Instant::now() + timeout;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while !guard.done {
            let now = Instant::now();
            if now >= deadline {
                return Err(InflectError::Stt(format!(
                    "dictation session timed out after {} s",
                    timeout.as_secs()
                )));
            }
            let (next, _) = self
                .cvar
                .wait_timeout(guard, deadline - now)
                .unwrap_or_else(|e| e.into_inner());
            guard = next;
        }
        Ok((
            guard.finished.take(),
            guard.delivery_fallback.take(),
            guard.last_error.take(),
        ))
    }
}

impl EngineObserver for SessionObserver {
    fn on_status_changed(&self, status: EngineStatus) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match status {
            EngineStatus::Recording { .. }
            | EngineStatus::Transcribing
            | EngineStatus::Polishing => {
                guard.saw_active = true;
                guard.in_delivering = false;
            }
            EngineStatus::Delivering => {
                guard.saw_active = true;
                guard.in_delivering = true;
            }
            EngineStatus::Ready | EngineStatus::NoModel | EngineStatus::NeedsPermission(_) => {
                guard.in_delivering = false;
                if guard.saw_active {
                    guard.done = true;
                    self.cvar.notify_all();
                }
            }
            EngineStatus::LoadingModel(_) => {}
        }
    }

    fn on_audio_level(&self, _level: AudioLevel) {}

    fn on_partial_text(&self, _text: String) {}

    fn on_dictation_finished(&self, entry: HistoryEntry) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.finished = Some(entry);
        guard.done = true;
        self.cvar.notify_all();
    }

    fn on_download_progress(&self, _progress: DownloadProgress) {}

    fn on_error(&self, error: InflectError) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.in_delivering {
            guard.delivery_fallback = Some(error.to_string());
        }
        guard.last_error = Some(error);
    }
}

pub fn run_wav_session(
    engine: &Engine,
    wav_path: &Path,
    mode: Option<&ModeId>,
    model: Option<&ModelId>,
    no_paste: bool,
) -> Result<DictationSessionOutcome> {
    if !wav_path.is_file() {
        return Err(InflectError::Io(format!(
            "WAV file does not exist: {}",
            wav_path.display()
        )));
    }

    let paste_permitted =
        engine.check_permission(PermissionKind::Accessibility) == PermissionState::Granted;
    let (paste_at_cursor, pre_clipboard_reason) = if no_paste {
        (false, Some("copied to clipboard (--no-paste)".to_owned()))
    } else if !paste_permitted {
        (
            false,
            Some(
                "copied to clipboard (paste not permitted: Accessibility permission not granted)"
                    .to_owned(),
            ),
        )
    } else {
        (true, None)
    };

    let current = engine.settings();
    let desired_paste = PasteBehavior {
        paste_at_cursor,
        restore_clipboard: paste_at_cursor,
    };
    let mut updated = current.clone();
    let mut changed = false;
    if let Some(m) = mode
        && &updated.mode != m
    {
        if updated.find_mode(m).is_none() {
            return Err(InflectError::Io(format!("unknown mode: {m}")));
        }
        updated.mode = m.clone();
        changed = true;
    }
    if let Some(m) = model
        && updated.speech_model.as_ref() != Some(m)
    {
        updated.speech_model = Some(m.clone());
        changed = true;
    }
    if updated.paste != desired_paste {
        updated.paste = desired_paste;
        changed = true;
    }
    if changed {
        engine.update_settings(updated)?;
    }

    engine.set_audio_wav(Some(wav_path))?;

    let observer = SessionObserver::new();
    engine.set_observer(Some(observer.clone()));
    let begin_res = engine.begin_dictation(RecordingTrigger::Hold);
    if let Err(err) = begin_res {
        engine.set_observer(None);
        return Err(err);
    }

    let waited = observer.wait_done(SESSION_TIMEOUT);
    engine.set_observer(None);

    let (finished, delivery_fallback, last_error) = waited?;
    let Some(entry) = finished else {
        return Err(last_error.unwrap_or_else(|| {
            InflectError::Stt(
                "dictation ended without a transcript (no audio or empty transcript)".to_owned(),
            )
        }));
    };

    let delivery = if let Some(detail) = pre_clipboard_reason {
        DeliveryReport {
            method: "clipboard".to_owned(),
            detail,
        }
    } else if let Some(reason) = delivery_fallback {
        DeliveryReport {
            method: "clipboard".to_owned(),
            detail: format!("copied to clipboard (paste fallback: {reason})"),
        }
    } else {
        DeliveryReport {
            method: "pasted".to_owned(),
            detail: "pasted at cursor".to_owned(),
        }
    };

    let overhead_ms = compute_overhead_ms(entry.timings);
    let pids = engine.helper_pids();
    let main_mem = self_mem();
    let stt_helper_mem = pids.stt_worker.and_then(mem_for_pid);
    let llm_helper_mem = pids.llm_worker.and_then(mem_for_pid);

    Ok(DictationSessionOutcome {
        entry,
        delivery,
        overhead_ms,
        main_mem,
        stt_helper_mem,
        llm_helper_mem,
    })
}

pub fn compute_overhead_ms(timings: Timings) -> Option<u32> {
    let total = timings.release_to_insert_ms?;
    let stages = timings
        .stt_ms
        .unwrap_or(0)
        .saturating_add(timings.polish_ms.unwrap_or(0))
        .saturating_add(timings.deliver_ms.unwrap_or(0));
    Some(total.saturating_sub(stages))
}

pub fn print_dictation_outcome(outcome: &DictationSessionOutcome) {
    let entry = &outcome.entry;
    let t = entry.timings;
    println!("{}", entry.final_text);
    println!(
        "delivery={} ({})",
        outcome.delivery.method, outcome.delivery.detail
    );
    println!(
        "mode={} model={} audio_ms={}",
        entry.mode, entry.model, entry.audio_ms
    );
    println!(
        "timings: key_down_to_first_sample_ms={} stt_ms={} polish_ms={} deliver_ms={} release_to_insert_ms={} overhead_ms={}",
        fmt_opt_u32(t.key_down_to_first_sample_ms),
        fmt_opt_u32(t.stt_ms),
        fmt_opt_u32(t.polish_ms),
        fmt_opt_u32(t.deliver_ms),
        fmt_opt_u32(t.release_to_insert_ms),
        fmt_opt_u32(outcome.overhead_ms),
    );
}

fn fmt_opt_u32(v: Option<u32>) -> String {
    v.map_or_else(|| "-".to_owned(), |n| n.to_string())
}
