//! What the window shows, and what each press does to it. Everything outside, such as History,
//! the clipboard and the settings, is an [`Effect`] that `window.rs` carries out.

use super::canvas::Picture;
use super::host::{HostState, Notice};
use super::icons::Icon;
use crate::recent::kept_from_password_field;
use crate::settings_menu::{MenuLists, SettingChange};
use crate::tray_model::TrayCommand;
use inflect_core::copy::{
    HISTORY_FIX_NOT_FOUND, PAGE_HISTORY, PAGE_SETTINGS, SETTINGS_ABOUT, SETTINGS_GENERAL,
    SETTINGS_PRIVACY,
};
use inflect_core::tokens::duration_ms;
use inflect_core::{HistoryEntry, HistoryId};
use std::collections::HashMap;
use std::time::Duration;

/// How many dictations are shown at first, and how many more each time.
pub const HISTORY_STEP: u32 = 50;

/// The text fields.
pub const SEARCH_FIELD: &str = "search";
pub const HEARD_FIELD: &str = "heard";
pub const MEANT_FIELD: &str = "meant";

/// The part of a page that scrolls.
pub const PAGE_SCROLL: &str = "page";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    History,
    Settings,
}

impl Page {
    pub const ALL: [Self; 2] = [Self::History, Self::Settings];

    pub const fn name(self) -> &'static str {
        match self {
            Self::History => PAGE_HISTORY,
            Self::Settings => PAGE_SETTINGS,
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::History => Icon::History,
            Self::Settings => Icon::Settings,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Privacy,
    About,
}

impl SettingsTab {
    pub const ALL: [Self; 3] = [Self::General, Self::Privacy, Self::About];

    pub const fn name(self) -> &'static str {
        match self {
            Self::General => SETTINGS_GENERAL,
            Self::Privacy => SETTINGS_PRIVACY,
            Self::About => SETTINGS_ABOUT,
        }
    }
}

/// Everything a press, a key or an answer can say.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Go(Page),
    Tab(SettingsTab),
    Host(Box<HostState>),
    Lists(MenuLists),
    Typed(&'static str, String),

    /// Opens a dictation, or closes the open one.
    Toggle(HistoryId),
    /// Shows or hides the words as they were said.
    Raw,
    Copy(HistoryId),
    /// The clipboard has the words of this dictation.
    Copied(HistoryId),
    CopiedShown,
    Delete(HistoryId),
    Older,
    /// History has a dictation more, or one fewer.
    HistoryChanged,
    History {
        search: String,
        /// Newest first, one more than asked for when there are older ones. `None` when History
        /// could not be read.
        entries: Option<Vec<HistoryEntry>>,
    },
    AppIcon(String, Option<Picture>),

    Fix(HistoryId),
    CloseSheet,
    Remember,
    /// What became of a correction: the spelling is in Vocabulary, or why it is not.
    Learned(Result<(), String>),

    Set(SettingChange),
    Run(TrayCommand),
    Browse(&'static str),
    /// Something that was asked for did not work.
    Failed(String),
    CloseNotice,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    LoadHistory {
        search: String,
        limit: u32,
    },
    Copy {
        id: HistoryId,
        words: String,
        /// Kept out of Windows' clipboard history.
        secret: bool,
    },
    Delete(HistoryId),
    Learn {
        id: HistoryId,
        edited: String,
    },
    Set(SettingChange),
    Run(TrayCommand),
    Browse(&'static str),
    After(Duration, Msg),
    /// Shows this part of the window from its start.
    ToTop(&'static str),
    Focus(&'static str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Past {
    Loading,
    Unreadable,
    Read,
}

/// Which dictation shows its buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Open {
    Newest,
    One(HistoryId),
    None,
}

/// The sheet of "Fix a word".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fix {
    pub id: HistoryId,
    pub heard: String,
    pub meant: String,
    pub problem: Option<String>,
}

pub struct Model {
    pub page: Page,
    pub tab: SettingsTab,
    pub host: HostState,
    pub lists: MenuLists,
    pub search: String,
    pub past: Past,
    pub entries: Vec<HistoryEntry>,
    /// There are older dictations than the ones shown.
    pub older: bool,
    limit: u32,
    pub open: Open,
    pub raw: bool,
    pub copied: Option<HistoryId>,
    pub fix: Option<Fix>,
    /// Something that did not work, until it is closed.
    pub failure: Option<Notice>,
    pub app_icons: HashMap<String, Option<Picture>>,
}

impl Model {
    pub fn new(host: HostState) -> Self {
        Self {
            page: Page::History,
            tab: SettingsTab::General,
            host,
            lists: MenuLists::default(),
            search: String::new(),
            past: Past::Loading,
            entries: Vec::new(),
            older: false,
            limit: HISTORY_STEP,
            open: Open::Newest,
            raw: false,
            copied: None,
            fix: None,
            failure: None,
            app_icons: HashMap::new(),
        }
    }

    /// What to read when the window opens.
    pub fn load(&self) -> Effect {
        Effect::LoadHistory {
            search: self.search.clone(),
            limit: self.limit + 1,
        }
    }

    pub fn entry(&self, id: &HistoryId) -> Option<&HistoryEntry> {
        self.entries.iter().find(|entry| &entry.id == id)
    }

    /// Whether `entry` shows its buttons. The newest does until another one is opened, unless
    /// that would show words kept from a password field.
    pub fn is_open(&self, entry: &HistoryEntry) -> bool {
        match &self.open {
            Open::Newest => {
                self.entries.first().is_some_and(|new| new.id == entry.id)
                    && !kept_from_password_field(entry)
            }
            Open::One(id) => id == &entry.id,
            Open::None => false,
        }
    }

    fn open(&mut self, open: Open) {
        self.open = open;
        self.raw = false;
    }

    pub fn update(&mut self, msg: Msg) -> Vec<Effect> {
        match msg {
            Msg::Go(page) => {
                if self.page == page {
                    return Vec::new();
                }
                self.page = page;
                vec![Effect::ToTop(PAGE_SCROLL)]
            }
            Msg::Tab(tab) => {
                self.page = Page::Settings;
                self.tab = tab;
                vec![Effect::ToTop(PAGE_SCROLL)]
            }
            Msg::Host(host) => {
                // How long dictations are kept decides what History has.
                let same_history = host.settings.history == self.host.settings.history;
                self.host = *host;
                if same_history {
                    Vec::new()
                } else {
                    vec![self.load()]
                }
            }
            Msg::Lists(lists) => {
                self.lists = lists;
                Vec::new()
            }
            Msg::Typed(SEARCH_FIELD, words) => {
                self.search = words;
                self.limit = HISTORY_STEP;
                self.open(Open::Newest);
                vec![Effect::ToTop(PAGE_SCROLL), self.load()]
            }
            Msg::Typed(field, words) => {
                if let Some(fix) = &mut self.fix {
                    match field {
                        HEARD_FIELD => fix.heard = words,
                        _ => fix.meant = words,
                    }
                    fix.problem = None;
                }
                Vec::new()
            }

            Msg::Toggle(id) => {
                let open = self.entry(&id).is_some_and(|entry| self.is_open(entry));
                self.open(if open { Open::None } else { Open::One(id) });
                Vec::new()
            }
            Msg::Raw => {
                self.raw = !self.raw;
                Vec::new()
            }
            Msg::Copy(id) => match self.entry(&id) {
                // The clipboard is the dictation's while one goes on.
                Some(entry) if !self.host.dictating => vec![Effect::Copy {
                    words: entry.final_text.replace('\0', ""),
                    secret: kept_from_password_field(entry),
                    id,
                }],
                _ => Vec::new(),
            },
            Msg::Copied(id) => {
                self.copied = Some(id);
                let shown = Duration::from_millis(duration_ms::CONFIRMATION);
                vec![Effect::After(shown, Msg::CopiedShown)]
            }
            Msg::CopiedShown => {
                self.copied = None;
                Vec::new()
            }
            Msg::Delete(id) => {
                self.entries.retain(|entry| entry.id != id);
                self.open(Open::Newest);
                vec![Effect::Delete(id)]
            }
            Msg::Older => {
                self.limit += HISTORY_STEP;
                vec![self.load()]
            }
            Msg::HistoryChanged => vec![self.load()],
            Msg::History { search, entries } => {
                if search != self.search {
                    return Vec::new();
                }
                match entries {
                    None => self.past = Past::Unreadable,
                    Some(mut entries) => {
                        self.past = Past::Read;
                        self.older = entries.len() > self.limit as usize;
                        entries.truncate(self.limit as usize);
                        self.entries = entries;
                    }
                }
                Vec::new()
            }
            Msg::AppIcon(app, picture) => {
                self.app_icons.insert(app, picture);
                Vec::new()
            }

            Msg::Fix(id) => {
                self.fix = Some(Fix {
                    id,
                    heard: String::new(),
                    meant: String::new(),
                    problem: None,
                });
                vec![Effect::Focus(HEARD_FIELD)]
            }
            Msg::CloseSheet => {
                self.fix = None;
                Vec::new()
            }
            Msg::Remember => self.remember(),
            Msg::Learned(Ok(())) => {
                self.fix = None;
                Vec::new()
            }
            Msg::Learned(Err(why)) => {
                match &mut self.fix {
                    Some(fix) => fix.problem = Some(why),
                    None => self.failure = Some(Notice::new(why)),
                }
                Vec::new()
            }

            Msg::Set(change) => vec![Effect::Set(change)],
            Msg::Run(command) => vec![Effect::Run(command)],
            Msg::Browse(page) => vec![Effect::Browse(page)],
            Msg::Failed(why) => {
                self.failure = Some(Notice::new(why));
                Vec::new()
            }
            Msg::CloseNotice => {
                self.failure = None;
                Vec::new()
            }
        }
    }

    fn remember(&mut self) -> Vec<Effect> {
        let Some(fix) = &self.fix else {
            return Vec::new();
        };
        if !fix.is_complete() {
            return Vec::new();
        }
        let (heard, meant) = (fix.heard.trim(), fix.meant.trim());
        let edited = self
            .entry(&fix.id)
            .filter(|entry| entry.final_text.contains(heard))
            .map(|entry| entry.final_text.replacen(heard, meant, 1));
        match edited {
            Some(edited) => vec![Effect::Learn {
                id: fix.id.clone(),
                edited,
            }],
            None => {
                if let Some(fix) = &mut self.fix {
                    fix.problem = Some(HISTORY_FIX_NOT_FOUND.to_owned());
                }
                Vec::new()
            }
        }
    }
}

impl Fix {
    pub fn is_complete(&self) -> bool {
        let (heard, meant) = (self.heard.trim(), self.meant.trim());
        !heard.is_empty() && !meant.is_empty() && heard != meant
    }
}
