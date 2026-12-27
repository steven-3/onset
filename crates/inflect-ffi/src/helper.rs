//! What to do with the news of `onset-helper`, for a shell that runs it. See `inflect_engine::helper`.

use crate::types::{FfiHelperServer, FfiHelperSettings};
use inflect_engine::{
    HelperAlert, HelperAttempt, HelperDesk, HelperItem, HelperLink, HelperNews, HelperServerView,
    HelperStanding,
};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mirror! { sent HelperNews:
    #[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
    pub enum FfiHelperNews {
        Waiting,
        Finished,
        Failed,
    }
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

mirror! { sent HelperAlert:
    /// See `HelperAlert`.
    #[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
    pub struct FfiHelperAlert {
        pub state: FfiHelperNews,
        pub title: String,
        pub what: String,
        pub line: String,
        pub opens: Option<String>,
        pub can_wait: bool,
    }
}

/// See `HelperView`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperView {
    pub machines: Vec<FfiHelperMachine>,
    pub attempt: Option<FfiHelperAttempt>,
    pub not_revoked: bool,
    pub waiting: Vec<FfiHelperItem>,
    pub alert: Option<FfiHelperAlert>,
    pub held_back: bool,
    pub wake_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiHelperOrders {
    pub open: Option<String>,
    pub save: Option<Vec<FfiHelperServer>>,
    pub restart: bool,
}

/// See `HelperDesk`. Every `now` is in milliseconds since 1970.
#[derive(uniffi::Object)]
pub struct FfiHelperDesk(Mutex<HelperDesk>);

#[uniffi::export]
impl FfiHelperDesk {
    #[uniffi::constructor]
    pub fn new(servers: Vec<FfiHelperServer>) -> Arc<Self> {
        let servers = servers.into_iter().map(Into::into).collect();
        Arc::new(Self(Mutex::new(HelperDesk::new(servers))))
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
        free: bool,
        menu_open: bool,
        now: u64,
    ) -> FfiHelperView {
        let view = self.desk().view(&choice.into(), free, menu_open, now);
        FfiHelperView {
            machines: view.servers.into_iter().map(Into::into).collect(),
            attempt: view.attempt.map(Into::into),
            not_revoked: view.not_revoked,
            waiting: view.waiting.into_iter().map(Into::into).collect(),
            alert: view.alert.map(Into::into),
            held_back: view.held_back,
            wake_at: view.wake_at,
        }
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
