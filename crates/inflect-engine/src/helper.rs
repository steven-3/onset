//! What the app does with the news of `onset-helper` (docs/HELPER.md): reads its frames, keeps what
//! waits, and decides what is shown, when, joined with what, and for how long. No clock, process
//! or screen: whoever asks gives the time in milliseconds since 1970 and says whether the screen
//! is free.
//!
//! `agenda` adds what is coming up in the calendar and the reminders, and `ask` what the user says to
//! Onset. There is one card at a time for all.

mod agenda;
mod ask;

pub use agenda::{
    AgendaEvent, AgendaItem, AgendaLink, AgendaOffset, AgendaReminder, AgendaZone, agenda_span,
};

pub use ask::{ShotOf, TalkDone, TalkOrder};

use agenda::Agenda;
use ask::Ask;
use inflect_core::tokens::duration_ms;
use inflect_core::{HelperServer, HelperSettings, HelperTold, copy};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Later brings an alert back after this long, if the thread still waits.
pub const LATER_MS: u64 = 15 * 60 * 1000;
/// An alert that something else took the place of counts as read after this long.
const READ_MS: u64 = duration_ms::NOTICE;
/// News that found no free moment for this long is dropped. What waits stays in the menu.
const STALE_MS: u64 = 60 * 60 * 1000;
/// How long a helper that started again has to name what still waits, once it is connected.
const CONFIRM_MS: u64 = 60 * 1000;
const LONGEST_FRAME: usize = 1024 * 1024;
const TITLE_CHARS: usize = 80;
const NAME_CHARS: usize = 40;
const LINE_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperNews {
    Waiting,
    Finished,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperStanding {
    Connecting,
    SigningIn,
    Connected,
    SignInNeeded,
    Unreachable,
    TooOld,
    /// The Keychain does not give the sign-in, such as while it is locked.
    #[serde(skip)]
    Locked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelperRefusal {
    BadAddress,
    NotFound,
    Denied,
    TimedOut,
    NoToken,
    TooManyServers,
    Keychain,
    #[serde(other)]
    BadCommand,
}

/// One thread. Every text in it came from outside: it is shown as it is and never acted on.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HelperItem {
    pub id: String,
    pub server: String,
    pub state: HelperNews,
    pub place: String,
    pub title: String,
    pub line: String,
    pub time: u64,
    pub link: Option<String>,
}

/// Where a thread opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperLink {
    /// In the T3 Code app on this computer.
    pub app: String,
    pub web: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperServerView {
    pub server: String,
    pub name: String,
    pub standing: HelperStanding,
}

/// The sign-in under way, or how the last one ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperAttempt {
    Asking,
    InBrowser,
    Refused(HelperRefusal),
    Done { name: String },
}

/// What a card or a row of the menu is about, for its symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelperMark {
    Waiting,
    Finished,
    Failed,
    Event,
    Flight,
    Evening,
    Reminder,
    /// The user turned a kind off.
    Off,
    /// A service was asked.
    Asking,
    /// It answered. The line is the answer, and not only about the title.
    Answer,
    Shot,
    List,
    /// Onset needs something before it can do that.
    Hint,
    /// A timer that runs or is over. Only the desk in Blood has any.
    Timer,
}

/// What the main button of a card does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperStep {
    /// Opens this thread.
    Open {
        id: String,
    },
    /// Opens the menu, which lists everything.
    Show,
    /// Joins the call of this event.
    Join {
        id: String,
    },
    /// Opens this event in the calendar.
    Event {
        id: String,
    },
    /// Marks this reminder as done.
    Done {
        id: String,
    },
    /// Turns the kind on again that was just turned off.
    Undo,
    /// Takes out the reminder that Onset just added.
    Unmake {
        id: String,
    },
    /// Takes out the event that Onset just added. Only the desk in Blood adds any.
    UnmakeEvent {
        id: String,
    },
    /// Ends this timer. Only the desk in Blood has any.
    StopTimer {
        id: u64,
    },
    Copy {
        text: String,
    },
    /// Shows this file in the Finder.
    Reveal {
        path: String,
    },
    /// Opens the settings of the helper.
    Settings,
    /// Opens System Settings where macOS allows it to add reminders, or to take screenshots.
    AllowReminders,
    AllowScreen,
    /// The card has no button.
    Nothing,
}

/// How the screen is, as the shell sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HelperScreen {
    /// No dictation, none of its messages, and nothing that an alert would disturb.
    pub free: bool,
    /// Only no dictation and none of its messages, which is enough for an answer to the user.
    pub bar_free: bool,
    /// Locked, asleep or with another user.
    pub away: bool,
    pub menu_open: bool,
    /// Since somebody last touched the computer.
    pub idle_ms: u64,
}

impl HelperScreen {
    fn shows(&self) -> bool {
        self.free && !self.menu_open
    }
}

/// What stands on the screen now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperAlert {
    /// Of the most urgent of what it tells.
    pub mark: HelperMark,
    /// Cut short where the line is full, so that `what` stays whole after it.
    pub title: String,
    pub what: String,
    /// The question, or the names of several threads. May be empty.
    pub line: String,
    /// A short list in place of the line.
    pub rows: Vec<HelperRow>,
    /// The word on its main button.
    pub button: String,
    pub step: HelperStep,
    /// It offers Later.
    pub can_wait: bool,
    /// It is of a kind that the user can turn off here.
    pub can_stop: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperRow {
    /// "10:30", "Tomorrow" or "Waits".
    pub when: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperView {
    pub servers: Vec<HelperServerView>,
    pub attempt: Option<HelperAttempt>,
    /// The machine disconnected last could not be asked to end the sign-in.
    pub not_revoked: bool,
    /// The newest first.
    pub waiting: Vec<HelperItem>,
    /// The next things of today and tomorrow.
    pub coming: Vec<AgendaItem>,
    pub alert: Option<HelperAlert>,
    /// Something would be shown if the screen were free.
    pub held_back: bool,
    /// When to ask again although nothing happened.
    pub wake_at: Option<u64>,
    /// Ask again when somebody touches the computer.
    pub wants_somebody: bool,
    /// Another day began: read the calendar and the reminders again.
    pub read_again: bool,
    /// Keep this in the settings.
    pub told: Option<Vec<HelperTold>>,
}

/// What a frame asks of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HelperOrders {
    /// A page for the browser.
    pub open: Option<String>,
    /// The connected machines changed: keep these in the settings.
    pub save: Option<Vec<HelperServer>>,
    /// The helper is of no more use. Start it again after a pause.
    pub restart: bool,
}

#[derive(Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Command<'a> {
    Connect { server: &'a str },
    Disconnect { server: &'a str },
    State,
    Retry,
}

#[derive(Deserialize)]
struct ServerState {
    server: String,
    name: String,
    state: HelperStanding,
}

#[derive(Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Frame {
    State {
        servers: Vec<ServerState>,
    },
    SignIn {
        server: String,
        url: String,
    },
    Connected {
        server: String,
        name: String,
    },
    SignInNeeded {
        server: String,
    },
    Unreachable {
        server: String,
    },
    TooOld {
        server: String,
    },
    Refused {
        server: String,
        why: HelperRefusal,
    },
    Disconnected {
        server: String,
        revoked: bool,
    },
    Waiting {
        item: HelperItem,
    },
    Finished {
        item: HelperItem,
    },
    Failed {
        item: HelperItem,
    },
    Summary {
        items: Vec<HelperItem>,
        more: u64,
    },
    NoLongerWaiting {
        ids: Vec<String>,
    },
    /// Of a newer helper.
    #[serde(other)]
    Unknown,
}

struct Waiting {
    item: HelperItem,
    /// When to tell it. None once it was told.
    due: Option<u64>,
    /// The helper started again and has not named it since.
    unsure: bool,
    /// Until when it may stay unsure.
    confirm_by: Option<u64>,
}

struct News {
    item: HelperItem,
    since: u64,
}

struct Shown {
    items: Vec<HelperItem>,
    /// Threads the helper left out of a summary.
    more: u64,
    since: u64,
    until: u64,
}

/// A machine the user disconnected, until the helper has done it.
struct Leaving {
    server: String,
    signed_in: bool,
}

struct Attempt {
    server: String,
    state: HelperAttempt,
}

#[derive(Default)]
pub struct HelperDesk {
    servers: Vec<HelperServerView>,
    attempt: Option<Attempt>,
    leaving: Vec<Leaving>,
    not_revoked: bool,
    waiting: Vec<Waiting>,
    news: VecDeque<News>,
    more: u64,
    shown: Option<Shown>,
    pointed_at: bool,
    /// The start of a frame whose rest is still to come.
    left: Vec<u8>,
    agenda: Agenda,
    ask: Ask,
}

impl HelperDesk {
    /// `servers` and `told` are those of the settings.
    pub fn new(servers: Vec<HelperServer>, told: Vec<HelperTold>) -> Self {
        let servers = servers
            .into_iter()
            .map(|known| HelperServerView {
                server: known.server,
                name: tidy(&known.name, NAME_CHARS),
                standing: HelperStanding::Connecting,
            })
            .collect();
        Self {
            servers,
            agenda: Agenda::new(told),
            ..Self::default()
        }
    }

    /// Whether the helper has anything to do. Without that it does not run.
    pub fn is_needed(&self) -> bool {
        !self.servers.is_empty()
            || !self.leaving.is_empty()
            || matches!(
                self.attempt,
                Some(Attempt {
                    state: HelperAttempt::Asking | HelperAttempt::InBrowser,
                    ..
                })
            )
    }

    /// A helper was started. The bytes are for it.
    pub fn started(&mut self) -> Vec<u8> {
        self.left.clear();
        let mut bytes = frame(&Command::State);
        for left in &self.leaving {
            let server = &left.server;
            bytes.extend(frame(&Command::Disconnect { server }));
        }
        bytes
    }

    /// The helper ended by itself. Whatever it still knew, a new one has to say again.
    pub fn ended(&mut self) {
        for there in &mut self.waiting {
            there.unsure = true;
            there.confirm_by = None;
        }
        for server in &mut self.servers {
            if server.standing == HelperStanding::Connected {
                server.standing = HelperStanding::Connecting;
            }
        }
        if let Some(attempt) = &mut self.attempt
            && matches!(
                attempt.state,
                HelperAttempt::Asking | HelperAttempt::InBrowser
            )
        {
            attempt.state = HelperAttempt::Refused(HelperRefusal::NoToken);
        }
    }

    pub fn connect(&mut self, address: &str) -> Vec<u8> {
        let server = address.trim();
        self.not_revoked = false;
        self.attempt = Some(Attempt {
            server: server.to_owned(),
            state: HelperAttempt::Asking,
        });
        frame(&Command::Connect { server })
    }

    /// The user closed the sheet. A machine that was never connected is forgotten again, and then
    /// there are bytes for the helper.
    pub fn stop_connecting(&mut self) -> Vec<u8> {
        self.not_revoked = false;
        match self.attempt.take() {
            Some(Attempt {
                server,
                state: HelperAttempt::Asking | HelperAttempt::InBrowser,
            }) if self.find(&server).is_none() => self.leave(&server, false),
            _ => Vec::new(),
        }
    }

    /// Forgets the machine at once. The helper then takes the sign-in out of the Keychain and ends
    /// it at the server.
    pub fn disconnect(&mut self, server: &str) -> Vec<u8> {
        self.not_revoked = false;
        let standing = self.find(server).map(|at| self.servers.remove(at).standing);
        self.waiting.retain(|there| there.item.server != server);
        self.news.retain(|news| news.item.server != server);
        self.take_from_shown(|item| item.server == server);
        self.leave(server, standing != Some(HelperStanding::SignInNeeded))
    }

    fn leave(&mut self, server: &str, signed_in: bool) -> Vec<u8> {
        self.leaving.push(Leaving {
            server: server.to_owned(),
            signed_in,
        });
        frame(&Command::Disconnect { server })
    }

    pub fn retry(&self) -> Vec<u8> {
        frame(&Command::Retry)
    }

    /// Bytes from the helper, in whatever pieces they come.
    pub fn receive(&mut self, bytes: &[u8], now: u64) -> HelperOrders {
        self.left.extend_from_slice(bytes);
        let mut orders = HelperOrders::default();
        let before = self.known();
        while let Some(length) = self.left.first_chunk::<4>() {
            let length = u32::from_le_bytes(*length) as usize;
            if length > LONGEST_FRAME {
                self.left.clear();
                orders.restart = true;
                break;
            }
            if self.left.len() < 4 + length {
                break;
            }
            let rest = self.left.split_off(4 + length);
            let whole = std::mem::replace(&mut self.left, rest);
            // A frame that nobody can read is of a newer helper, or of none.
            if let Ok(frame) = serde_json::from_slice(&whole[4..]) {
                self.take(frame, now, &mut orders);
            }
        }
        let known = self.known();
        orders.save = (known != before).then_some(known);
        orders
    }

    fn take(&mut self, frame: Frame, now: u64, orders: &mut HelperOrders) {
        match frame {
            Frame::State { servers } => {
                for known in &mut self.servers {
                    known.standing = match servers.iter().find(|it| it.server == known.server) {
                        Some(there) => there.state,
                        None if known.standing == HelperStanding::Locked => HelperStanding::Locked,
                        // The settings name a machine whose sign-in is gone from the Keychain.
                        None => HelperStanding::SignInNeeded,
                    };
                }
                // Signed in, and the settings do not know: they were restored, or never saved.
                for there in servers {
                    if there.state != HelperStanding::SigningIn
                        && self.find(&there.server).is_none()
                        && !self.leaving.iter().any(|it| it.server == there.server)
                    {
                        self.remember(&there.server, &there.name, there.state);
                    }
                }
            }
            Frame::SignIn { server, url } => {
                if let Some(attempt) = &mut self.attempt
                    && attempt.state == HelperAttempt::Asking
                    && is_web_page(&url)
                {
                    attempt.server = server;
                    attempt.state = HelperAttempt::InBrowser;
                    orders.open = Some(url);
                }
            }
            Frame::Connected { server, name } => {
                self.remember(&server, &name, HelperStanding::Connected);
                for there in &mut self.waiting {
                    if there.unsure && there.item.server == server {
                        there.confirm_by = Some(now + CONFIRM_MS);
                    }
                }
                if let Some(attempt) = &mut self.attempt
                    && attempt.server == server
                {
                    attempt.state = HelperAttempt::Done {
                        name: tidy(&name, NAME_CHARS),
                    };
                }
            }
            Frame::SignInNeeded { server } => {
                self.stand(&server, HelperStanding::SignInNeeded);
            }
            Frame::Unreachable { server } => self.stand(&server, HelperStanding::Unreachable),
            Frame::TooOld { server } => {
                self.stand(&server, HelperStanding::TooOld);
                // Signed in, but without events `connected` never comes. Its row says why.
                if self.attempt.as_ref().is_some_and(|it| it.server == server) {
                    if self.find(&server).is_none() {
                        self.remember(&server, "", HelperStanding::TooOld);
                    }
                    self.attempt = None;
                }
            }
            Frame::Refused { server, why } => {
                if server.is_empty() && why == HelperRefusal::Keychain {
                    for known in &mut self.servers {
                        known.standing = HelperStanding::Locked;
                    }
                    orders.restart = true;
                }
                if let Some(attempt) = &mut self.attempt
                    && (attempt.state == HelperAttempt::Asking
                        || attempt.state == HelperAttempt::InBrowser && attempt.server == server)
                {
                    attempt.state = HelperAttempt::Refused(why);
                }
            }
            Frame::Disconnected { server, revoked } => {
                if let Some(at) = self.leaving.iter().position(|it| it.server == server) {
                    let left = self.leaving.remove(at);
                    self.not_revoked |= left.signed_in && !revoked;
                }
            }
            Frame::Unknown => {}
            Frame::Waiting { item } | Frame::Finished { item } | Frame::Failed { item } => {
                self.add(item, now);
            }
            Frame::Summary { items, more } => {
                // The newest comes first, and is told first.
                for item in items.into_iter().rev() {
                    self.add(item, now);
                }
                self.more = self.more.saturating_add(more);
            }
            Frame::NoLongerWaiting { ids } => {
                self.waiting.retain(|there| !ids.contains(&there.item.id));
                self.take_from_shown(|item| {
                    item.state == HelperNews::Waiting && ids.contains(&item.id)
                });
            }
        }
    }

    fn add(&mut self, mut item: HelperItem, now: u64) {
        item.title = tidy(&item.title, TITLE_CHARS);
        item.place = tidy(&item.place, NAME_CHARS);
        item.line = tidy(&item.line, LINE_CHARS);
        if item.title.is_empty() {
            item.title = copy::HELPER_UNTITLED.to_owned();
        }
        let before = self
            .waiting
            .iter()
            .position(|there| there.item.id == item.id)
            .map(|at| self.waiting.remove(at));
        if item.state != HelperNews::Waiting {
            self.news.push_back(News { item, since: now });
            return;
        }
        let same =
            before.filter(|before| before.item.time == item.time && before.item.line == item.line);
        if same.is_none() {
            // Another question in the thread. What the screen says about it is out of date.
            self.take_from_shown(|shown| shown.id == item.id);
        }
        self.waiting.push(Waiting {
            item,
            due: same.map_or(Some(now), |before| before.due),
            unsure: false,
            confirm_by: None,
        });
    }

    fn find(&self, server: &str) -> Option<usize> {
        self.servers.iter().position(|known| known.server == server)
    }

    fn stand(&mut self, server: &str, standing: HelperStanding) {
        if let Some(at) = self.find(server) {
            self.servers[at].standing = standing;
        }
    }

    fn remember(&mut self, server: &str, name: &str, standing: HelperStanding) {
        let name = match tidy(name, NAME_CHARS) {
            name if name.is_empty() => host(server).to_owned(),
            name => name,
        };
        let known = HelperServerView {
            server: server.to_owned(),
            name,
            standing,
        };
        match self.find(server) {
            Some(at) => self.servers[at] = known,
            None => self.servers.push(known),
        }
    }

    /// The connected machines, for the settings.
    pub fn known(&self) -> Vec<HelperServer> {
        self.servers
            .iter()
            .map(|known| HelperServer {
                server: known.server.clone(),
                name: known.name.clone(),
            })
            .collect()
    }

    fn take_from_shown(&mut self, gone: impl Fn(&HelperItem) -> bool) {
        if let Some(shown) = &mut self.shown {
            shown.items.retain(|item| !gone(item));
            if shown.items.is_empty() {
                self.close();
            }
        }
    }

    fn close(&mut self) {
        self.shown = None;
        self.pointed_at = false;
    }

    /// What is on the screen from now on. `free` is false while a dictation or one of its messages
    /// is there, and whenever an alert would disturb. An open menu shows what waits by itself.
    pub fn view(&mut self, choice: &HelperSettings, screen: &HelperScreen, now: u64) -> HelperView {
        let menu_open = screen.menu_open;
        if self.agenda.choice != *choice {
            self.agenda.choice = choice.clone();
        }
        self.waiting
            .retain(|there| there.confirm_by.is_none_or(|by| now < by));
        self.news.retain(|news| {
            now < news.since + STALE_MS
                && match news.item.state {
                    HelperNews::Failed => choice.failed,
                    _ => choice.finished,
                }
        });
        for there in &mut self.waiting {
            if menu_open || !choice.waiting {
                there.due = there.due.filter(|due| choice.waiting && *due > now);
            }
        }
        self.ask.end_shown(screen.bar_free, self.pointed_at, now);
        // An answer goes before all news, which then waits as it does for a dictation.
        let screen = &HelperScreen {
            free: screen.free && !self.ask.is_shown(),
            ..*screen
        };
        let free = screen.shows();
        self.end_shown(free, menu_open, now);
        self.agenda.end_shown(screen, self.pointed_at, now);
        // One card at a time: first what stands at a time, then the threads, then what can wait.
        for turn in 0..3 {
            if !free || self.shown.is_some() || self.agenda.is_shown() {
                break;
            }
            self.pointed_at = false;
            match turn {
                1 => self.show_next(now),
                _ => self.agenda.show_next(screen, turn == 0, now),
            }
        }
        let due = |there: &Waiting| there.due.is_some_and(|due| due <= now);
        let wake_at = self
            .waiting
            .iter()
            .flat_map(|there| [there.due.filter(|due| *due > now), there.confirm_by])
            .flatten()
            .chain(
                self.shown
                    .iter()
                    .filter(|_| !self.pointed_at)
                    .map(|shown| shown.until),
            )
            .chain(self.agenda.wake_at(screen, self.pointed_at, now))
            .chain(self.ask.wake_at(self.pointed_at))
            .min();
        let (agenda_held_back, wants_somebody) = self.agenda.waits(screen, now);
        let threads_held_back =
            self.shown.is_none() && (!self.news.is_empty() || self.waiting.iter().any(due));
        HelperView {
            servers: self.servers.clone(),
            attempt: self.attempt.as_ref().map(|it| it.state.clone()),
            not_revoked: self.not_revoked,
            waiting: self.waiting_items(),
            coming: self.agenda.coming(now),
            alert: self
                .ask
                .alert()
                .or_else(|| self.shown.as_ref().map(alert))
                .or_else(|| self.agenda.alert(now)),
            held_back: !free && (threads_held_back || agenda_held_back),
            wake_at,
            wants_somebody,
            read_again: self.agenda.is_stale(now),
            told: self.agenda.take_unsaved(),
        }
    }

    fn waiting_items(&self) -> Vec<HelperItem> {
        let mut items: Vec<_> = self.waiting.iter().map(|it| it.item.clone()).collect();
        items.sort_by_key(|item| std::cmp::Reverse(item.time));
        items
    }

    fn end_shown(&mut self, free: bool, menu_open: bool, now: u64) {
        let Some(shown) = &self.shown else { return };
        if free {
            if !self.pointed_at && now >= shown.until {
                self.close();
            }
            return;
        }
        let read = menu_open || now >= shown.since + READ_MS;
        if let Some(shown) = self.shown.take()
            && !read
        {
            self.more = self.more.saturating_add(shown.more);
            for item in shown.items.into_iter().rev() {
                if item.state != HelperNews::Waiting {
                    self.news.push_front(News { item, since: now });
                } else if let Some(there) = self.waiting.iter_mut().find(|it| it.item.id == item.id)
                {
                    there.due = Some(now);
                }
            }
        }
        self.close();
    }

    /// Everything there is to tell goes into one alert, the newest first.
    fn show_next(&mut self, now: u64) {
        let mut items: Vec<_> = self.news.drain(..).map(|news| news.item).collect();
        for there in &mut self.waiting {
            if there.due.is_some_and(|due| due <= now) {
                there.due = None;
                items.push(there.item.clone());
            }
        }
        let more = std::mem::take(&mut self.more);
        if items.is_empty() {
            return;
        }
        items.sort_by_key(|item| std::cmp::Reverse(item.time));
        let waits = items.iter().any(|item| item.state == HelperNews::Waiting);
        let time = if waits {
            duration_ms::HELPER_WAITING
        } else {
            duration_ms::HELPER_NEWS
        };
        self.pointed_at = false;
        self.shown = Some(Shown {
            items,
            more,
            since: now,
            until: now + time,
        });
    }

    /// The pointer came onto the alert or left it. It stays while the pointer does.
    pub fn pointed(&mut self, over: bool, now: u64) {
        self.pointed_at =
            over && (self.shown.is_some() || self.agenda.is_shown() || self.ask.is_shown());
        if over {
            return;
        }
        if let Some(shown) = &mut self.shown {
            shown.until = shown.until.max(now + READ_MS);
        }
        self.agenda.stay(now);
        self.ask.stay(now);
    }

    /// The user chose Later: what still waits then comes back.
    pub fn later(&mut self, now: u64) {
        for item in self.shown.take().into_iter().flat_map(|shown| shown.items) {
            if let Some(there) = self.waiting.iter_mut().find(|it| it.item.id == item.id) {
                there.due = Some(now + LATER_MS);
            }
        }
        self.agenda.later(now);
        self.close();
    }

    /// The user went where the alert leads. Only an answer takes a thread out of the menu.
    pub fn opened(&mut self) {
        self.close();
        self.agenda.close();
        self.ask.close();
    }

    /// What the calendar and the reminders hold in `agenda_span`. Give it again when they change.
    pub fn set_agenda(
        &mut self,
        events: Vec<AgendaEvent>,
        reminders: Vec<AgendaReminder>,
        zone: AgendaZone,
        now: u64,
    ) {
        self.agenda.set(events, reminders, zone, now);
    }

    /// Both are turned off, or may not be read any more.
    pub fn clear_agenda(&mut self) {
        self.agenda.clear();
    }

    /// The user wants no more cards of this kind. Its setting is to be turned off.
    pub fn stop_kind(&mut self, now: u64) -> Option<&'static str> {
        self.pointed_at = false;
        self.agenda.stop(now)
    }

    /// The setting that `stop_kind` named is to be turned on again.
    pub fn undo_stop(&mut self) -> Option<&'static str> {
        self.pointed_at = false;
        self.agenda.undo()
    }

    /// The shell marks this reminder as done.
    pub fn reminder_done(&mut self, id: &str) {
        self.pointed_at = false;
        self.agenda.done(id);
    }

    /// Where something in the agenda opens. `joins`: its call, when it has one.
    pub fn agenda_link(&self, id: &str, joins: bool) -> Option<AgendaLink> {
        self.agenda.link(id, joins)
    }

    /// Where the thread opens, if its link is one of the two that may be followed.
    pub fn link(&self, id: &str) -> Option<HelperLink> {
        let shown = self.shown.iter().flat_map(|shown| &shown.items);
        self.waiting
            .iter()
            .map(|there| &there.item)
            .chain(shown)
            .find(|item| item.id == id)
            .and_then(thread_link)
    }
}

/// How a machine stands and what to do about it. `address` stands beside the good news.
pub fn helper_standing_line(standing: HelperStanding, address: &str) -> String {
    match standing {
        HelperStanding::Connecting => copy::HELPER_CONNECTING.to_owned(),
        HelperStanding::SigningIn => copy::HELPER_IN_BROWSER.to_owned(),
        HelperStanding::Connected => format!("{} · {}", copy::SERVICE_CONNECTED, host(address)),
        HelperStanding::SignInNeeded => copy::HELPER_SIGN_IN_NEEDED.to_owned(),
        HelperStanding::Unreachable => copy::HELPER_UNREACHABLE.to_owned(),
        HelperStanding::TooOld => copy::HELPER_TOO_OLD.to_owned(),
        HelperStanding::Locked => copy::HELPER_LOCKED.to_owned(),
    }
}

pub fn helper_refusal_line(why: HelperRefusal) -> &'static str {
    match why {
        HelperRefusal::BadAddress => copy::HELPER_BAD_ADDRESS,
        HelperRefusal::NotFound => copy::HELPER_NOT_FOUND,
        HelperRefusal::Denied => copy::HELPER_DENIED,
        HelperRefusal::TimedOut => copy::HELPER_TIMED_OUT,
        HelperRefusal::NoToken => copy::HELPER_NO_TOKEN,
        HelperRefusal::TooManyServers => copy::HELPER_TOO_MANY,
        HelperRefusal::Keychain => copy::HELPER_KEYCHAIN,
        HelperRefusal::BadCommand => copy::HELPER_BAD_COMMAND,
    }
}

/// The pause before a helper that ended is started again, after so many ends in a row.
pub fn helper_restart_pause_ms(ends: u32) -> u64 {
    (1000 << ends.min(9)).min(5 * 60 * 1000)
}

fn alert(shown: &Shown) -> HelperAlert {
    let count = |state| shown.items.iter().filter(|it| it.state == state).count() as u64;
    let waiting = count(HelperNews::Waiting);
    let failed = count(HelperNews::Failed);
    let opens = |id: &str| {
        let step = HelperStep::Open { id: id.to_owned() };
        (copy::HELPER_OPEN.to_owned(), step)
    };
    if let ([item], 0) = (&shown.items[..], shown.more) {
        let (mark, what, line) = match item.state {
            HelperNews::Waiting => (HelperMark::Waiting, copy::HELPER_WAITS, &*item.line),
            HelperNews::Finished => (HelperMark::Finished, copy::HELPER_FINISHED, ""),
            HelperNews::Failed => (HelperMark::Failed, copy::HELPER_FAILED, ""),
        };
        let (button, step) = opens(&item.id);
        return HelperAlert {
            mark,
            title: item.title.clone(),
            what: what.to_owned(),
            line: line.to_owned(),
            rows: Vec::new(),
            button,
            step,
            can_wait: waiting > 0,
            can_stop: false,
        };
    }
    let names: Vec<_> = shown.items.iter().map(|item| item.title.as_str()).collect();
    let (button, step) = if waiting == 0 {
        opens(&shown.items[0].id)
    } else {
        (copy::HELPER_SHOW.to_owned(), HelperStep::Show)
    };
    HelperAlert {
        mark: if waiting > 0 {
            HelperMark::Waiting
        } else if failed > 0 {
            HelperMark::Failed
        } else {
            HelperMark::Finished
        },
        title: copy::helper_count(waiting, count(HelperNews::Finished), failed, shown.more),
        what: String::new(),
        line: names.join(", "),
        rows: Vec::new(),
        button,
        step,
        can_wait: waiting > 0,
        can_stop: false,
    }
}

/// Text from outside on one line, without what hides or turns around what is shown. The helper does
/// this too, but nothing here depends on that.
fn tidy(text: &str, most: usize) -> String {
    let hidden = |c: char| {
        matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}'
            | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fff0}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e0fff}')
    };
    let shown: String = text
        .chars()
        .filter(|c| !hidden(*c))
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let line = shown.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= most {
        return line;
    }
    let cut: String = line.chars().take(most - 1).collect();
    format!("{}…", cut.trim_end())
}

/// `mini.example.ts.net` of `https://mini.example.ts.net`.
fn host(server: &str) -> &str {
    server.split_once("://").map_or(server, |(_, host)| host)
}

/// A page of a sign-in: over https, or on this computer.
fn is_web_page(url: &str) -> bool {
    let host = |rest: &str| {
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let host = &rest[..end];
        host.split_once(':')
            .map_or(host, |(name, _)| name)
            .to_owned()
    };
    !url.chars().any(|c| c.is_control() || c.is_whitespace())
        && (url
            .strip_prefix("https://")
            .is_some_and(|rest| !host(rest).is_empty())
            || url
                .strip_prefix("http://")
                .is_some_and(|rest| matches!(&*host(rest), "localhost" | "127.0.0.1")))
}

const HOSTED_APP: &str = "https://app.t3.codes";

/// `<server or T3 Code's web app>/threads/<machine>/<thread>`, and the same thread in the app.
fn thread_link(item: &HelperItem) -> Option<HelperLink> {
    let web = item.link.as_deref()?;
    let path = web
        .strip_prefix(HOSTED_APP)
        .or_else(|| web.strip_prefix(item.server.as_str()))?;
    let (machine, thread) = path.strip_prefix("/threads/")?.split_once('/')?;
    let plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.~%".contains(&b))
    };
    (plain(machine) && plain(thread)).then(|| HelperLink {
        app: format!("t3code://threads/{machine}/{thread}"),
        web: web.to_owned(),
    })
}

fn frame(command: &Command) -> Vec<u8> {
    let json = serde_json::to_vec(command).expect("a command is plain text");
    let mut bytes = (json.len() as u32).to_le_bytes().to_vec();
    bytes.extend(json);
    bytes
}

#[cfg(test)]
mod tests;
