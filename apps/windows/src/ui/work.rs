//! What the window asks of the engine and the system, on a thread of its own: History's file, an
//! audio driver and the shell can each take their time.

use super::app_icon::app_icon;
use super::model::Msg;
use crate::menu_lists::{Microphones, SpeechModels};
use crate::menu_reader::MenuSource;
use crate::presenter::user_error_message;
use crate::settings_menu::MenuLists;
use inflect_core::HistoryId;
use inflect_core::copy::HISTORY_FIX_TOO_LONG;
use inflect_engine::{Engine, HistoryQuery};
use std::collections::VecDeque;
use std::io;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Job {
    History {
        search: String,
        limit: u32,
    },
    Delete(HistoryId),
    Learn {
        id: HistoryId,
        edited: String,
    },
    /// The microphones and speech models that Settings choose from.
    Lists,
    AppIcon {
        app: String,
        side: u32,
    },
}

/// The thread ends when this is dropped, after the job it is at.
pub struct Worker(Sender<Job>);

impl Worker {
    /// `answer` is called on the new thread.
    pub fn spawn(
        engine: Option<Engine>,
        answer: impl Fn(Msg) + Send + 'static,
    ) -> io::Result<Self> {
        let (jobs, asked) = channel();
        thread::Builder::new()
            .name("inflect-window-work".to_owned())
            .spawn(move || run(engine.as_ref(), &asked, &answer))?;
        Ok(Self(jobs))
    }

    pub fn ask(&self, job: Job) {
        // It fails only when the thread is gone, which nothing here can change.
        let _ = self.0.send(job);
    }
}

fn run(engine: Option<&Engine>, asked: &Receiver<Job>, answer: &dyn Fn(Msg)) {
    let mut waiting = VecDeque::new();
    loop {
        if waiting.is_empty() {
            match asked.recv() {
                Ok(job) => waiting.push_back(job),
                Err(_) => return,
            }
        }
        waiting.extend(asked.try_iter());
        let Some(job) = waiting.pop_front() else {
            continue;
        };
        // Only the last search still matters.
        let is_history = |job: &Job| matches!(job, Job::History { .. });
        if is_history(&job) && waiting.iter().any(is_history) {
            continue;
        }
        if let Some(msg) = work(engine, job) {
            answer(msg);
        }
    }
}

fn work(engine: Option<&Engine>, job: Job) -> Option<Msg> {
    match job {
        Job::History { search, limit } => {
            let query = HistoryQuery {
                search: (!search.trim().is_empty()).then(|| search.clone()),
                limit: Some(limit),
                ..HistoryQuery::default()
            };
            let entries = engine?.query_history(&query).ok();
            Some(Msg::History { search, entries })
        }
        Job::Delete(id) => Some(match engine?.delete_history_entry(&id) {
            Ok(_) => Msg::HistoryChanged,
            Err(err) => Msg::Failed(format!(
                "Could not delete the dictation: {}",
                user_error_message(&err)
            )),
        }),
        Job::Learn { id, edited } => Some(Msg::Learned(
            match engine?.learn_from_correction(&id, &edited) {
                Ok(Some(_)) => Ok(()),
                Ok(None) => Err(HISTORY_FIX_TOO_LONG.to_owned()),
                Err(err) => Err(user_error_message(&err)),
            },
        )),
        Job::Lists => Some(Msg::Lists(MenuLists {
            microphones: Some(Microphones.read()),
            speech_models: Some(
                engine.and_then(|engine| SpeechModels::new(engine.paths().clone()).read()),
            ),
        })),
        Job::AppIcon { app, side } => {
            let icon = app_icon(&app, side);
            Some(Msg::AppIcon(app, icon))
        }
    }
}
