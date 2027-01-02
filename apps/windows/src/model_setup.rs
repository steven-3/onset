//! Which models Onset still needs, when it asks for them, and what a download that stops means.
//! No network and no threads: `model_thread.rs` does what this decides.
//!
//! There are two that Onset looks after: the speech model, without which it does nothing, and the
//! optional rewriting model, which only the person asks for. The others of the catalog come when
//! the person chooses one in the window.

use inflect_core::{
    DownloadPhase, DownloadProgress, InflectError, SPEAKER_MODEL, WebFault, rename_replacing,
};
use inflect_models::{RETRY_DELAYS, SpaceShort};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::Path;
use std::time::Duration;
use std::{fs, io};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRole {
    Speech,
    Rewrite,
    /// Another one, by its place in the catalog.
    Other(u8),
}

/// Why a download ended without the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// Nothing came.
    Unreachable,
    /// It stopped in the middle. What came is kept.
    Interrupted,
    /// Windows does not trust the server's certificate, as when a security program answers.
    NotTrusted,
    /// The server answered with an error.
    Refused,
    /// The file that came is not the one the catalog names.
    Damaged,
    NoSpace(SpaceShort),
    /// The file is there and is the right one, or was not looked at yet, and does not load.
    DoesNotLoad,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModelState {
    #[default]
    Unknown,
    Installed,
    Missing(Option<Problem>),
    /// The share that is here, once the server has answered.
    Downloading(Option<u8>),
    Checking,
    /// The person asked for it while another one came. It waits for that.
    Queued,
    /// The speech model that is set is gone, and another one is installed.
    NotChosen,
}

impl ModelState {
    pub fn is_busy(self) -> bool {
        matches!(self, Self::Downloading(_) | Self::Checking)
    }
}

/// How far each model is, and the size of the speech model's download.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ModelStates {
    pub speech: ModelState,
    pub rewrite: ModelState,
    pub speech_bytes: u64,
    /// The others that were asked for since Onset started, by their place in the catalog.
    pub others: Vec<(u8, ModelState)>,
}

impl ModelStates {
    pub fn state(&self, role: ModelRole) -> ModelState {
        match role {
            ModelRole::Speech => self.speech,
            ModelRole::Rewrite => self.rewrite,
            ModelRole::Other(at) => self
                .others
                .iter()
                .find(|(other, _)| *other == at)
                .map_or(ModelState::Unknown, |(_, state)| *state),
        }
    }

    /// Whether a download that ran in `before` has ended.
    pub fn came_since(&self, before: &Self) -> bool {
        let others = before.others.iter().map(|(at, _)| ModelRole::Other(*at));
        let mut roles = others.chain([ModelRole::Speech, ModelRole::Rewrite]);
        roles.any(|role| before.state(role).is_busy() && !self.state(role).is_busy())
    }

    fn set(&mut self, role: ModelRole, state: ModelState) {
        match role {
            ModelRole::Speech => self.speech = state,
            ModelRole::Rewrite => self.rewrite = state,
            ModelRole::Other(at) => {
                self.others.retain(|(other, _)| *other != at);
                self.others.push((at, state));
            }
        }
    }
}

/// The download of the speaker model for "Write only my voice". The engine runs it, when the
/// setting is turned on and after a start that finds it unfinished.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SpeakerDownload {
    #[default]
    None,
    Runs(ModelState),
    /// Why it ended, in the engine's words.
    Failed(String),
}

impl SpeakerDownload {
    /// `None` for another model.
    pub fn of(progress: &DownloadProgress) -> Option<Self> {
        if progress.model_id.as_str() != SPEAKER_MODEL {
            return None;
        }
        Some(match (Progress::of(progress), &progress.phase) {
            (Some(Progress::Connecting), _) => Self::Runs(ModelState::Downloading(None)),
            (Some(Progress::Percent(share)), _) => Self::Runs(ModelState::Downloading(Some(share))),
            (Some(Progress::Checking), _) => Self::Runs(ModelState::Checking),
            (None, DownloadPhase::Failed { message }) if message != "cancelled" => {
                Self::Failed(message.clone())
            }
            (None, _) => Self::None,
        })
    }

    pub fn runs(&self) -> bool {
        matches!(self, Self::Runs(_))
    }
}

/// What Onset remembers of the first start, in a file of its own beside History. It holds no
/// setting: a person changes none of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The question about the speech model was answered.
    pub speech_asked: bool,
    /// The person wants it and it is not here yet.
    pub speech_wanted: bool,
    pub rewrite_wanted: bool,
    /// The first words were read.
    pub welcomed: bool,
}

/// What the models folder and the settings say.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// The speech model that is set.
    pub chosen: Option<String>,
    /// The installed speech models, and whether each is the one the engine takes when none is set.
    pub speech: Vec<(String, bool)>,
    pub rewrite: bool,
    /// The speech model the next dictation would use did not load when it was last tried.
    pub broken: bool,
}

/// How far a download is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Connecting,
    Percent(u8),
    Checking,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// `None` when the folder could not be read.
    Found(Option<Found>),
    /// The question about this model was answered.
    Answered(ModelRole, bool),
    /// The download was chosen in the window.
    Get(ModelRole),
    Cancel(ModelRole),
    Welcomed,
    Progress(u64, Progress),
    Ended(u64, Result<(), Problem>),
    /// `Setup::due` has come.
    Due,
}

/// What the thread does next, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    Remember(Memory),
    /// Answer with `Msg::Found`.
    Look,
    /// Make this speech model the one that is set.
    Select(String),
    Download(ModelRole, u64),
    /// Tell the running download to stop. It may take a moment.
    Stop,
    Tell(News),
}

/// What the window thread hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    States(ModelStates),
    AskForSpeech,
    /// Onset starts without a speech model, and the person was asked before.
    StillMissing,
    /// The speech model just came and is set.
    SpeechReady,
    /// Onset can dictate and the person has not read the first words.
    Welcome,
    /// `answer`: the person just asked for the speech model and nothing came of it.
    Failed {
        role: ModelRole,
        problem: Problem,
        answer: bool,
    },
}

impl Progress {
    /// `None` for the end of a download, which has its own message.
    pub fn of(progress: &DownloadProgress) -> Option<Self> {
        match progress.phase {
            DownloadPhase::Resolving => Some(Self::Connecting),
            DownloadPhase::Downloading => {
                let total = progress.total_bytes.unwrap_or(0).max(1);
                let percent = progress.downloaded_bytes.saturating_mul(100) / total;
                // All of it is here only once it is checked.
                Some(Self::Percent(percent.min(99) as u8))
            }
            DownloadPhase::Verifying => Some(Self::Checking),
            DownloadPhase::Completed | DownloadPhase::Failed { .. } => None,
        }
    }
}

/// An unreadable file counts as a first start: the worst that follows is a question asked again.
pub fn load_memory(path: &Path) -> Memory {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_memory(path: &Path, memory: &Memory) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let fresh = path.with_extension("json.new");
    fs::write(&fresh, serde_json::to_vec(memory)?)?;
    rename_replacing(&fresh, path)
}

/// Why `err` ended a download that had got to `reached`.
pub fn problem_of(
    err: &InflectError,
    reached: Progress,
    space_short: Option<SpaceShort>,
) -> Problem {
    match (space_short, err, reached) {
        (Some(short), ..) => Problem::NoSpace(short),
        (None, InflectError::Network(text), _) if WebFault::of(text) == WebFault::NotTrusted => {
            Problem::NotTrusted
        }
        (None, InflectError::Network(text), _) if WebFault::of(text) == WebFault::Refused => {
            Problem::Refused
        }
        (None, InflectError::Network(_), Progress::Connecting) => Problem::Unreachable,
        (None, InflectError::Network(_), Progress::Percent(_)) => Problem::Interrupted,
        (None, InflectError::Network(_), Progress::Checking) => Problem::Damaged,
        _ => Problem::Other,
    }
}

struct Run {
    role: ModelRole,
    number: u64,
    /// The person asked for this one, rather than a start or a retry.
    clicked: bool,
    /// The first share this run reported, and whether more came since.
    first: Option<u8>,
    moved: bool,
}

pub struct Setup {
    /// The speech model to download, by its catalog id.
    recommended: String,
    memory: Memory,
    states: ModelStates,
    runs: u64,
    run: Option<Run>,
    retry: Option<(ModelRole, Duration)>,
    /// What to get once the download that runs has ended, and whether the person asked for it.
    queued: VecDeque<(ModelRole, bool)>,
    failures: usize,
    looked: bool,
    asked: bool,
    welcome_told: bool,
    /// The speech model this run set. One that does not stay set is not set again.
    selected: Option<String>,
    /// The speech model that is set was installed at the last look.
    usable: bool,
    /// The speech model came in this run and that is not said yet.
    came: bool,
}

impl Setup {
    pub fn new(recommended: String, memory: Memory, speech_bytes: u64) -> Self {
        Self {
            recommended,
            memory,
            states: ModelStates {
                speech_bytes,
                ..ModelStates::default()
            },
            runs: 0,
            run: None,
            retry: None,
            queued: VecDeque::new(),
            failures: 0,
            looked: false,
            asked: false,
            welcome_told: false,
            selected: None,
            usable: false,
            came: false,
        }
    }

    /// When to send `Msg::Due`.
    pub fn due(&self) -> Option<Duration> {
        self.retry.map(|(_, at)| at)
    }

    pub fn handle(&mut self, msg: Msg, now: Duration) -> Vec<Do> {
        let (memory, states) = (self.memory, self.states.clone());
        let mut todo = Vec::new();
        match msg {
            Msg::Found(None) => {}
            Msg::Found(Some(found)) => self.found(found, &mut todo),
            Msg::Answered(role, yes) => {
                if role == ModelRole::Speech {
                    self.memory.speech_asked = true;
                }
                if yes {
                    self.begin(role, true, &mut todo);
                }
            }
            Msg::Get(role) => self.begin(role, true, &mut todo),
            Msg::Cancel(role) => {
                if self.run.as_ref().is_some_and(|run| run.role == role) {
                    self.run = None;
                    todo.push(Do::Stop);
                }
                self.retry = self.retry.filter(|(waiting, _)| *waiting != role);
                self.queued.retain(|(waiting, _)| *waiting != role);
                self.want(role, false);
                self.states.set(role, ModelState::Missing(None));
                self.begin_queued(&mut todo);
            }
            Msg::Welcomed => self.memory.welcomed = true,
            Msg::Progress(number, progress) => self.progress(number, progress),
            Msg::Ended(number, result) => self.ended(number, result, now, &mut todo),
            Msg::Due => {
                if let Some((role, at)) = self.retry
                    && now >= at
                {
                    self.begin(role, false, &mut todo);
                }
            }
        }
        // What is remembered is on disk before anything it leads to starts, and the states are
        // known before the news that goes with them.
        if self.states != states {
            let first_news = todo
                .iter()
                .position(|act| matches!(act, Do::Tell(_)))
                .unwrap_or(todo.len());
            todo.insert(first_news, Do::Tell(News::States(self.states.clone())));
        }
        if self.memory != memory {
            let at = usize::from(todo.first() == Some(&Do::Stop));
            todo.insert(at, Do::Remember(self.memory));
        }
        todo
    }

    /// Remembers what the next start takes up. Another model waits for a new press.
    fn want(&mut self, role: ModelRole, wanted: bool) {
        match role {
            ModelRole::Speech => self.memory.speech_wanted = wanted,
            ModelRole::Rewrite => self.memory.rewrite_wanted = wanted,
            ModelRole::Other(_) => {}
        }
    }

    fn begin(&mut self, role: ModelRole, clicked: bool, todo: &mut Vec<Do>) {
        if let Some(run) = &self.run {
            let waits = self.queued.iter().any(|(waiting, _)| *waiting == role);
            if clicked && run.role != role && !waits {
                self.queued.push_back((role, true));
                self.want(role, true);
                self.states.set(role, ModelState::Queued);
            }
            return;
        }
        if let Some((waiting, _)) = self.retry.take()
            && waiting != role
        {
            self.queued.push_front((waiting, false));
        }
        if clicked {
            self.failures = 0;
        }
        self.queued.retain(|(waiting, _)| *waiting != role);
        self.want(role, true);
        self.runs += 1;
        self.run = Some(Run {
            role,
            number: self.runs,
            clicked,
            first: None,
            moved: false,
        });
        self.states.set(role, ModelState::Downloading(None));
        todo.push(Do::Download(role, self.runs));
    }

    /// One download at a time, and one that waits for the network goes before the next.
    fn begin_queued(&mut self, todo: &mut Vec<Do>) {
        if self.run.is_none()
            && self.retry.is_none()
            && let Some((role, clicked)) = self.queued.pop_front()
        {
            self.begin(role, clicked, todo);
        }
    }

    fn found(&mut self, found: Found, todo: &mut Vec<Do>) {
        let installed = |id: &String| found.speech.iter().any(|(have, _)| have == id);
        self.usable = found.chosen.as_ref().is_some_and(installed);
        let speech = match &found.chosen {
            _ if found.broken => ModelState::Missing(Some(Problem::DoesNotLoad)),
            Some(_) if self.usable => ModelState::Installed,
            None if found.speech.iter().any(|(_, taken)| *taken) => ModelState::Installed,
            _ if found.speech.is_empty() => ModelState::Missing(None),
            Some(_) => ModelState::NotChosen,
            None => {
                let id = &found.speech[0].0;
                if self.selected.as_ref() != Some(id) {
                    self.selected = Some(id.clone());
                    todo.extend([Do::Select(id.clone()), Do::Look]);
                    return;
                }
                ModelState::NotChosen
            }
        };
        let rewrite = if found.rewrite {
            ModelState::Installed
        } else {
            ModelState::Missing(None)
        };
        for (role, now) in [(ModelRole::Speech, speech), (ModelRole::Rewrite, rewrite)] {
            let running = self.run.as_ref().is_some_and(|run| run.role == role);
            let state = self.states.state(role);
            // A download that waits, and why the last one ended, say more than what is missing.
            let keeps = match state {
                ModelState::Queued => now != ModelState::Installed,
                ModelState::Missing(Some(_)) => matches!(now, ModelState::Missing(_)),
                _ => false,
            };
            if !running && !keeps {
                self.states.set(role, now);
            }
        }
        let first_look = !std::mem::replace(&mut self.looked, true);
        match speech {
            ModelState::Installed => {
                if std::mem::take(&mut self.came) {
                    todo.push(Do::Tell(News::SpeechReady));
                }
                if !self.memory.welcomed && !std::mem::replace(&mut self.welcome_told, true) {
                    todo.push(Do::Tell(News::Welcome));
                }
                if first_look && self.memory.rewrite_wanted && !found.rewrite {
                    self.begin(ModelRole::Rewrite, false, todo);
                }
            }
            ModelState::Missing(Some(Problem::DoesNotLoad)) => {}
            ModelState::Missing(_) if self.run.is_some() => {}
            ModelState::Missing(_) if first_look && self.memory.speech_wanted => {
                self.begin(ModelRole::Speech, false, todo);
            }
            ModelState::Missing(_) if !self.memory.speech_asked => {
                if !std::mem::replace(&mut self.asked, true) {
                    todo.push(Do::Tell(News::AskForSpeech));
                }
            }
            ModelState::Missing(_) if first_look => todo.push(Do::Tell(News::StillMissing)),
            _ => {}
        }
    }

    fn progress(&mut self, number: u64, progress: Progress) {
        let Some(run) = self.run.as_mut().filter(|run| run.number == number) else {
            return;
        };
        let state = match progress {
            Progress::Connecting => ModelState::Downloading(None),
            Progress::Percent(percent) => {
                run.moved |= *run.first.get_or_insert(percent) != percent;
                ModelState::Downloading(Some(percent))
            }
            Progress::Checking => ModelState::Checking,
        };
        let role = run.role;
        self.states.set(role, state);
    }

    fn ended(
        &mut self,
        number: u64,
        result: Result<(), Problem>,
        now: Duration,
        todo: &mut Vec<Do>,
    ) {
        let Some(run) = self.run.take_if(|run| run.number == number) else {
            return;
        };
        let Err(problem) = result else {
            self.failures = 0;
            self.want(run.role, false);
            match run.role {
                ModelRole::Speech => {
                    self.came = true;
                    if !self.usable {
                        todo.push(Do::Select(self.recommended.clone()));
                    }
                }
                ModelRole::Rewrite => {}
                // No look says that one is here.
                ModelRole::Other(_) => self.states.set(run.role, ModelState::Installed),
            }
            todo.push(Do::Look);
            self.begin_queued(todo);
            return;
        };
        self.states
            .set(run.role, ModelState::Missing(Some(problem)));
        if run.moved {
            self.failures = 0;
        }
        if matches!(
            problem,
            Problem::Unreachable | Problem::Interrupted | Problem::Refused
        ) {
            let delay = RETRY_DELAYS.get(self.failures);
            self.retry = delay.map(|delay| (run.role, now + *delay));
            self.failures += 1;
        }
        // One that nobody asked for just now, and that got nowhere, only shows in the window.
        if run.clicked || run.moved {
            todo.push(Do::Tell(News::Failed {
                role: run.role,
                problem,
                answer: run.role == ModelRole::Speech && run.clicked && !run.moved,
            }));
        }
        self.begin_queued(todo);
    }
}

#[cfg(test)]
#[path = "model_setup_tests.rs"]
mod tests;
