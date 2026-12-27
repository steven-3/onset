//! What the window asks of the engine and the system, on a thread of its own: History's file, an
//! audio driver and the shell can each take their time.

use super::app_icon::app_icon;
use super::edit::{Edit, apply};
use super::model::Msg;
use super::modes::{ModeMsg, Tried};
use super::services::{ServiceMsg, Verdict};
use crate::menu_lists::read_lists;
use crate::presenter::user_error_message;
use inflect_core::copy::{
    HISTORY_FIX_TOO_LONG, SERVICE_BAD_KEY, SERVICE_NOT_AVAILABLE, SERVICE_TEST_PASSED,
    SERVICE_UNREACHABLE, SERVICE_WRONG_MODEL,
};
use inflect_core::{HistoryId, ModeId, ProviderId};
use inflect_engine::{ConnectionVerdict, Engine, HistoryQuery};
use inflect_platform::windows::open_apps;
use std::collections::VecDeque;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};

const FAULT: &str = "Something went wrong. Try again.";

#[derive(Debug, Clone, PartialEq)]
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
    /// The microphones that Settings choose from, and the installed models.
    Lists,
    Words,
    /// The open apps that can get a style.
    Apps,
    Edit(Edit),
    Try {
        mode: ModeId,
        words: String,
        number: u64,
    },
    Test {
        id: ProviderId,
        number: u64,
    },
    AppIcon {
        app: String,
        side: u32,
    },
}

/// The thread ends when this is dropped, after the job it is at.
pub struct Worker(Sender<Job>);

type Answer = Arc<dyn Fn(Msg) + Send + Sync>;

impl Worker {
    /// `answer` is called on the new thread.
    pub fn spawn(
        engine: Option<Engine>,
        answer: impl Fn(Msg) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let (jobs, asked) = channel();
        let answer: Answer = Arc::new(answer);
        thread::Builder::new()
            .name("inflect-window-work".to_owned())
            .spawn(move || {
                // SAFETY: This thread's own apartment, for the shell's icons.
                let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
                run(engine.as_ref(), &asked, &answer);
                if entered {
                    // SAFETY: Pairs with the call above. Nothing made in the apartment is left.
                    unsafe { CoUninitialize() };
                }
            })?;
        Ok(Self(jobs))
    }

    pub fn ask(&self, job: Job) {
        // It fails only when the thread is gone, which nothing here can change.
        let _ = self.0.send(job);
    }
}

fn run(engine: Option<&Engine>, asked: &Receiver<Job>, answer: &Answer) {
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
        // A fault in one job must not leave the pages without an answer to all later ones.
        let done = catch_unwind(AssertUnwindSafe(|| work(engine, job, answer)));
        if let Some(msg) = done.unwrap_or_else(|_| Some(Msg::Failed(FAULT.to_owned()))) {
            answer(msg);
        }
    }
}

fn work(engine: Option<&Engine>, job: Job, answer: &Answer) -> Option<Msg> {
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
        Job::Lists => {
            let (lists, installed) = read_lists(engine.map(|engine| engine.paths().clone()));
            Some(Msg::Lists(lists, installed))
        }
        Job::Words => Some(Msg::Words(engine?.list_vocab().ok())),
        Job::Apps => Some(Msg::Apps(open_apps())),
        Job::Edit(edit) => Some(Msg::Edited(
            apply(engine?, edit).map_err(|err| user_error_message(&err)),
        )),
        Job::Try {
            mode,
            words,
            number,
        } => {
            let engine = engine?.clone();
            let failed = answer_later(answer, move || {
                let written = engine.polish_text(&words, Some(&mode), None);
                Msg::Mode(ModeMsg::Tried(
                    number,
                    written
                        .map(|run| Tried {
                            words: run.final_text,
                            rules_only: run.fallback_reason.is_some() && !run.used_llm,
                        })
                        .map_err(|err| user_error_message(&err)),
                ))
            });
            failed.map(|why| Msg::Mode(ModeMsg::Tried(number, Err(why))))
        }
        Job::Test { id, number } => {
            let engine = engine?.clone();
            let failed = answer_later(answer, move || {
                let verdict = match engine.test_provider(&id) {
                    Ok(found) => verdict(found),
                    Err(err) => unreachable(user_error_message(&err)),
                };
                Msg::Service(ServiceMsg::Tested(number, verdict))
            });
            failed.map(|why| Msg::Service(ServiceMsg::Tested(number, unreachable(why))))
        }
        Job::AppIcon { app, side } => {
            let icon = app_icon(&app, side);
            Some(Msg::AppIcon(app, icon))
        }
    }
}

/// Answers from a thread of its own, so that a model or a server that takes its time holds up no
/// other page. Returns why the thread could not start.
fn answer_later(answer: &Answer, work: impl FnOnce() -> Msg + Send + 'static) -> Option<String> {
    let answer = Arc::clone(answer);
    thread::Builder::new()
        .name("inflect-window-ask".to_owned())
        .spawn(move || answer(work()))
        .err()
        .map(|err| err.to_string())
}

fn verdict(found: ConnectionVerdict) -> Verdict {
    let (works, name, detail) = match found {
        ConnectionVerdict::Works => (true, SERVICE_TEST_PASSED, String::new()),
        ConnectionVerdict::BadKey { detail } => (false, SERVICE_BAD_KEY, detail),
        ConnectionVerdict::WrongModel { detail } => (false, SERVICE_WRONG_MODEL, detail),
        ConnectionVerdict::Unreachable { detail } => return unreachable(detail),
        ConnectionVerdict::NotAvailable { detail } => (false, SERVICE_NOT_AVAILABLE, detail),
    };
    Verdict {
        works,
        name,
        detail,
    }
}

fn unreachable(detail: String) -> Verdict {
    Verdict {
        works: false,
        name: SERVICE_NOT_AVAILABLE,
        SERVICE_UNREACHABLE,
        detail,
    }
}
