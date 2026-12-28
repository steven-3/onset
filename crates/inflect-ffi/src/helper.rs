//! What to do with the news of `onset-helper`, for a shell that runs it. See `inflect_engine::helper`.

use crate::types::{FfiHelperServer, FfiHelperSettings, FfiHelperTold};
use inflect_engine::{
    AgendaEvent, AgendaItem, AgendaLink, AgendaOffset, AgendaReminder, AgendaZone, HelperAlert,
    HelperAttempt, HelperDesk, HelperItem, HelperLink, HelperMark, HelperRow, HelperScreen,
    HelperServerView, HelperStanding, HelperStep, NoAnswer, ShotOf, TalkDone, TalkOrder,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mirror! { sent HelperMark:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiHelperMark {
        Waiting,
        Finished,
        Failed,
        Event,
        Flight,
        Evening,
        Reminder,
        Off,
        Asking,
        Answer,
        Shot,
        List,
        Hint,
        Timer,
    }
}

mirror! { sent HelperStep:
    /// See `HelperStep`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiHelperStep {
        Open { id: String },
        Show,
        Join { id: String },
        Event { id: String },
        Done { id: String },
        Undo,
        Unmake { id: String },
        UnmakeEvent { id: String },
        StopTimer { id: u64 },
        Copy { text: String },
        Reveal { path: String },
        Settings,
        AllowReminders,
        AllowScreen,
        Nothing,
    }
}

mirror! { received HelperScreen:
    /// See `HelperScreen`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperScreen {
        pub free: bool,
        pub bar_free: bool,
        pub away: bool,
        pub menu_open: bool,
        pub idle_ms: u64,
    }
}

mirror! { received AgendaEvent:
    /// See `AgendaEvent`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAgendaEvent {
        pub id: String,
        pub title: String,
        pub place: String,
        pub texts: Vec<String>,
        pub start: u64,
        pub end: u64,
        pub travel_ms: u64,
        pub all_day: bool,
        pub skipped: bool,
    }
}

mirror! { received AgendaReminder:
    /// See `AgendaReminder`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAgendaReminder {
        pub id: String,
        pub title: String,
        pub due: u64,
        pub whole_day: bool,
    }
}

mirror! { received AgendaOffset:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAgendaOffset {
        pub since: u64,
        pub seconds: i32,
    }
}

/// See `AgendaZone`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgendaZone {
    pub offsets: Vec<FfiAgendaOffset>,
    pub twelve_hours: bool,
}

impl From<FfiAgendaZone> for AgendaZone {
    fn from(value: FfiAgendaZone) -> Self {
        Self {
            offsets: value.offsets.into_iter().map(Into::into).collect(),
            twelve_hours: value.twelve_hours,
        }
    }
}

mirror! { sent AgendaItem:
    /// See `AgendaItem`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiAgendaItem {
        pub id: String,
        pub mark: FfiHelperMark,
        pub title: String,
        pub when: String,
        pub joins: bool,
    }
}

mirror! { sent AgendaLink:
    /// See `AgendaLink`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiAgendaLink {
        Call { web: String },
        Event { id: String, start: u64 },
        Reminder { id: String },
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgendaSpan {
    pub from: u64,
    pub to: u64,
}

/// What to read from the calendar and the reminders at this time.
#[uniffi::export]
pub fn agenda_span(zone: FfiAgendaZone, now: u64) -> FfiAgendaSpan {
    let (from, to) = inflect_engine::agenda_span(&zone.into(), now);
    FfiAgendaSpan { from, to }
}

mirror! { sent HelperItem:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperItem {
        pub id: String,
        pub place: String,
        pub title: String,
        pub line: String,
        pub time: u64,
    }
}

mirror! { sent HelperLink:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperLink {
        pub app: String,
        pub web: String,
    }
}

/// One connected machine, with the sentence that says how it stands.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperMachine {
    pub server: String,
    pub name: String,
    pub line: String,
    pub needs_sign_in: bool,
    /// The line is about something that does not work.
    pub trouble: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHelperAttempt {
    Asking,
    InBrowser,
    Refused { why: String },
    Done { name: String },
}

mirror! { sent HelperRow:
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperRow {
        pub when: String,
        pub title: String,
    }
}

/// See `HelperAlert`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperAlert {
    pub mark: FfiHelperMark,
    pub title: String,
    pub what: String,
    pub line: String,
    pub rows: Vec<FfiHelperRow>,
    pub button: String,
    pub step: FfiHelperStep,
    pub can_wait: bool,
    pub can_stop: bool,
    /// Whose news it is, by the id of its connection. None for more than one, and for what is no news.
    #[uniffi(default = None)]
    pub source: Option<String>,
}

impl From<HelperAlert> for FfiHelperAlert {
    fn from(value: HelperAlert) -> Self {
        // The engine in Rust hears of T3 Code alone.
        let is_thread = matches!(value.step, HelperStep::Open { .. } | HelperStep::Show);
        Self {
            source: is_thread.then(|| "t3_code".to_owned()),
            mark: value.mark.into(),
            title: value.title,
            what: value.what,
            line: value.line,
            rows: value.rows.into_iter().map(Into::into).collect(),
            button: value.button,
            step: value.step.into(),
            can_wait: value.can_wait,
            can_stop: value.can_stop,
        }
    }
}

mirror! { sent ShotOf:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiShotOf {
        Window,
        Part,
        Screen,
    }
}

mirror! { sent TalkOrder:
    /// See `TalkOrder`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiTalkOrder {
        Nothing,
        Shot { of: FfiShotOf, copies: bool },
        Remind { title: String, due: u64, whole_day: bool },
        Unmake { id: String },
        AddEvent { title: String, start: u64, end: u64, whole_day: bool },
        RemoveEvent { id: String },
        FindApp,
        OpenApp { path: String },
        OpenPage { address: String },
        Open { id: String },
        Ask { id: u64, system: String, user: String },
    }
}

mirror! { both NoAnswer:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiNoAnswer {
        Off,
        TooSlow,
        Offline,
        Failed,
    }
}

mirror! { both TalkDone:
    /// See `TalkDone`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiTalkDone {
        Reminded { id: String },
        RemindersRefused,
        ReminderFailed,
        Unmade { removed: bool },
        EventAdded { id: String },
        EventRefused,
        EventFailed,
        EventRemoved { removed: bool },
        AppFailed,
        ShotSaved { path: String },
        ShotCopied,
        ShotCancelled,
        ShotRefused,
        ShotFailed,
        Answered { id: u64, answer: String },
        NotAnswered { id: u64, why: FfiNoAnswer },
    }
}

/// See `HelperView`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperView {
    pub machines: Vec<FfiHelperMachine>,
    pub attempt: Option<FfiHelperAttempt>,
    pub not_revoked: bool,
    pub waiting: Vec<FfiHelperItem>,
    pub coming: Vec<FfiAgendaItem>,
    pub alert: Option<FfiHelperAlert>,
    pub held_back: bool,
    pub wake_at: Option<u64>,
    pub wants_somebody: bool,
    pub read_again: bool,
    pub told: Option<Vec<FfiHelperTold>>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperOrders {
    pub open: Option<String>,
    pub save: Option<Vec<FfiHelperServer>>,
    pub restart: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiConnectionState {
    NotInstalled,
    Off,
    Connecting,
    On,
    NeedsYou,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FfiConnectionStep {
    Connect,
    Disconnect,
    SignIn { server: String },
    Manage,
    Allow,
    SystemSettings,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiConnectionAction {
    pub step: FfiConnectionStep,
    pub label: String,
}

/// One row of what Onset is connected to. See `Connection` in
/// `blood/engine/helper/connections.blood`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiConnection {
    pub id: String,
    pub name: String,
    pub state: FfiConnectionState,
    pub line: String,
    pub action: Option<FfiConnectionAction>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiHelperSupport {
    Ready,
    OldSystem,
    NotBuilt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiAgendaAccess {
    Unasked,
    Asking,
    Granted,
    Limited,
    Refused,
}

/// What only the app knows. See `Around` in `blood/engine/helper/connections.blood`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiConnectionsAround {
    pub support: FfiHelperSupport,
    pub calendar: Option<FfiAgendaAccess>,
    pub reminders: Option<FfiAgendaAccess>,
    pub grok: bool,
    pub grok_answers: bool,
    pub grok_bot: bool,
}

/// See `Place` in `blood/engine/helper/agents.blood`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiAgentPlace {
    pub app: String,
    pub folder: String,
}

/// See `HelperDesk`. Every `now` is in milliseconds since 1970.
#[derive(uniffi::Object)]
pub struct FfiHelperDesk(Mutex<HelperDesk>);

#[uniffi::export]
impl FfiHelperDesk {
    #[uniffi::constructor]
    pub fn new(servers: Vec<FfiHelperServer>, told: Vec<FfiHelperTold>) -> Arc<Self> {
        let servers = servers.into_iter().map(Into::into).collect();
        let told = told.into_iter().map(Into::into).collect();
        Arc::new(Self(Mutex::new(HelperDesk::new(servers, told))))
    }

    pub fn is_needed(&self) -> bool {
        self.desk().is_needed()
    }

    pub fn started(&self) -> Vec<u8> {
        self.desk().started()
    }

    pub fn ended(&self) {
        self.desk().ended();
    }

    pub fn connect(&self, address: String) -> Vec<u8> {
        self.desk().connect(&address)
    }

    pub fn stop_connecting(&self) -> Vec<u8> {
        self.desk().stop_connecting()
    }

    pub fn disconnect(&self, server: String) -> Vec<u8> {
        self.desk().disconnect(&server)
    }

    /// Only the engine in Blood, which the Mac app ships, has these rows.
    pub fn connections(&self, _around: FfiConnectionsAround) -> Vec<FfiConnection> {
        Vec::new()
    }

    // Claude Code and Codex are connected only by the engine in Blood too.

    pub fn look_at_agents(&self, _program: String) -> Vec<u8> {
        Vec::new()
    }

    pub fn connect_agent(&self, _id: String, _program: String) -> Vec<u8> {
        Vec::new()
    }

    pub fn disconnect_agent(&self, _id: String, _program: String) -> Vec<u8> {
        Vec::new()
    }

    pub fn place(&self, _id: String) -> Option<FfiAgentPlace> {
        None
    }

    pub fn known(&self) -> Vec<FfiHelperServer> {
        self.desk().known().into_iter().map(Into::into).collect()
    }

    pub fn retry(&self) -> Vec<u8> {
        self.desk().retry()
    }

    pub fn receive(&self, bytes: Vec<u8>, now: u64) -> FfiHelperOrders {
        let orders = self.desk().receive(&bytes, now);
        FfiHelperOrders {
            open: orders.open,
            save: orders
                .save
                .map(|servers| servers.into_iter().map(Into::into).collect()),
            restart: orders.restart,
        }
    }

    pub fn view(
        &self,
        choice: FfiHelperSettings,
        screen: FfiHelperScreen,
        now: u64,
    ) -> FfiHelperView {
        let view = self.desk().view(&choice.into(), &screen.into(), now);
        FfiHelperView {
            machines: view.servers.into_iter().map(Into::into).collect(),
            attempt: view.attempt.map(Into::into),
            not_revoked: view.not_revoked,
            waiting: view.waiting.into_iter().map(Into::into).collect(),
            coming: view.coming.into_iter().map(Into::into).collect(),
            alert: view.alert.map(Into::into),
            held_back: view.held_back,
            wake_at: view.wake_at,
            wants_somebody: view.wants_somebody,
            read_again: view.read_again,
            told: view
                .told
                .map(|told| told.into_iter().map(Into::into).collect()),
        }
    }

    /// See `HelperDesk::talked`. `zone` covers the next 400 days here.
    pub fn talked(
        &self,
        words: String,
        choice: FfiHelperSettings,
        service: Option<String>,
        zone: FfiAgendaZone,
        now: u64,
    ) -> FfiTalkOrder {
        self.desk()
            .talked(
                &words,
                &choice.into(),
                service.as_deref(),
                &zone.into(),
                now,
            )
            .into()
    }

    /// For the Blood engine, whose follow-ups take the earlier questions of the card along. Here each
    /// question stands alone.
    pub fn talk_started(&self, _now: u64) {}

    /// For the live chat, which only the Blood engine has.
    pub fn chat_started(&self, _shortcut: String) {}

    pub fn chat_ended(&self, _answers_the_rest: bool, _now: u64) {}

    pub fn chat_waits(&self, _words: String) -> bool {
        false
    }

    pub fn next_words(&self, _now: u64) -> Option<String> {
        None
    }

    /// See `HelperDesk::talk_part`.
    pub fn talk_part(&self, id: u64, text: String) -> bool {
        self.desk().talk_part(id, &text)
    }

    pub fn talk_done(&self, done: FfiTalkDone, now: u64) {
        self.desk().talk_done(done.into(), now);
    }

    pub fn escape(&self) -> bool {
        self.desk().escape()
    }

    pub fn pointed(&self, over: bool, now: u64) {
        self.desk().pointed(over, now);
    }

    pub fn later(&self, now: u64) {
        self.desk().later(now);
    }

    pub fn opened(&self) {
        self.desk().opened();
    }

    pub fn set_agenda(
        &self,
        events: Vec<FfiAgendaEvent>,
        reminders: Vec<FfiAgendaReminder>,
        zone: FfiAgendaZone,
        now: u64,
    ) {
        let events = events.into_iter().map(Into::into).collect();
        let reminders = reminders.into_iter().map(Into::into).collect();
        self.desk().set_agenda(events, reminders, zone.into(), now);
    }

    pub fn clear_agenda(&self) {
        self.desk().clear_agenda();
    }

    /// Answers with the setting to turn off.
    pub fn stop_kind(&self, now: u64) -> Option<String> {
        self.desk().stop_kind(now).map(str::to_owned)
    }

    /// Answers with the setting to turn on again.
    pub fn undo_stop(&self) -> Option<String> {
        self.desk().undo_stop().map(str::to_owned)
    }

    pub fn reminder_done(&self, id: String) {
        self.desk().reminder_done(&id);
    }

    pub fn agenda_link(&self, id: String, joins: bool) -> Option<FfiAgendaLink> {
        self.desk().agenda_link(&id, joins).map(Into::into)
    }

    pub fn link(&self, id: String) -> Option<FfiHelperLink> {
        self.desk().link(&id).map(Into::into)
    }
}

impl FfiHelperDesk {
    fn desk(&self) -> MutexGuard<'_, HelperDesk> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The pause before a helper that ended by itself is started again.
#[uniffi::export]
pub fn helper_restart_pause_ms(ends: u32) -> u64 {
    inflect_engine::helper_restart_pause_ms(ends)
}

impl From<HelperServerView> for FfiHelperMachine {
    fn from(value: HelperServerView) -> Self {
        Self {
            line: inflect_engine::helper_standing_line(value.standing, &value.server),
            needs_sign_in: value.standing == HelperStanding::SignInNeeded,
            trouble: matches!(
                value.standing,
                HelperStanding::SignInNeeded
                    | HelperStanding::Unreachable
                    | HelperStanding::TooOld
                    | HelperStanding::Locked
            ),
            server: value.server,
            name: value.name,
        }
    }
}

impl From<HelperAttempt> for FfiHelperAttempt {
    fn from(value: HelperAttempt) -> Self {
        match value {
            HelperAttempt::Asking => Self::Asking,
            HelperAttempt::InBrowser => Self::InBrowser,
            HelperAttempt::Refused(why) => Self::Refused {
                why: inflect_engine::helper_refusal_line(why).to_owned(),
            },
            HelperAttempt::Done { name } => Self::Done { name },
        }
    }
}
