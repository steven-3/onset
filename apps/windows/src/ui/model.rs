//! What the window shows, and what each press does to it. Everything outside, such as History,
//! the clipboard and the settings, is an [`Effect`] that `window.rs` carries out.

use super::canvas::Picture;
use super::edit::Edit;
use super::host::{HostState, Notice, WindowCommand};
use super::icons::Icon;
use super::modes::{ModeMsg, ModeSheet, TrySheet};
use super::services::{ServiceMsg, ServiceSheet};
use super::vocabulary::{WORD_SEARCH_FIELD, WordMsg, WordSheet};
use crate::model_setup::ModelRole;
use crate::recent::kept_from_password_field;
use crate::settings_menu::{MenuLists, SettingChange};
use inflect_core::copy::{
    self, HISTORY_FIX_NOT_FOUND, ModelLicense, PAGE_HISTORY, PAGE_MODELS, PAGE_MODES,
    PAGE_SETTINGS, PAGE_VOCABULARY, SETTINGS_ABOUT, SETTINGS_GENERAL, SETTINGS_PRIVACY,
};
use inflect_core::tokens::duration_ms;
use inflect_core::{
    AppContext, HistoryEntry, HistoryId, InstalledModel, LanguageModels, Mode, ModeId, ModelKind,
    ModelSpec, ProviderId, VocabEntry,
};
use inflect_models::builtin_catalog;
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
    Modes,
    Vocabulary,
    Models,
    Settings,
}

impl Page {
    pub const ALL: [Self; 5] = [
        Self::History,
        Self::Modes,
        Self::Vocabulary,
        Self::Models,
        Self::Settings,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::History => PAGE_HISTORY,
            Self::Modes => PAGE_MODES,
            Self::Vocabulary => PAGE_VOCABULARY,
            Self::Models => PAGE_MODELS,
            Self::Settings => PAGE_SETTINGS,
        }
    }

    pub const fn icon(self) -> Icon {
        match self {
            Self::History => Icon::History,
            Self::Modes => Icon::Modes,
            Self::Vocabulary => Icon::Vocabulary,
            Self::Models => Icon::Models,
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
    /// What the settings choose from, and every installed model. `None` when the models folder
    /// could not be read.
    Lists(MenuLists, Option<Vec<InstalledModel>>),
    /// The open apps that can get a style of their own.
    Apps(Vec<AppContext>),
    /// `None` when Vocabulary could not be read.
    Words(Option<Vec<VocabEntry>>),
    Typed(&'static str, String),

    /// Opens a dictation, or closes the open one.
    Toggle(HistoryId),
    /// Shows or hides the words as they were said.
    Raw,
    Copy(HistoryId),
    /// The clipboard has the words of this dictation.
    Copied(HistoryId),
    CopiedShown(HistoryId),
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

    Word(WordMsg),
    Mode(ModeMsg),
    Service(ServiceMsg),
    /// Asks before something is taken away.
    Confirm(Box<Confirm>),
    Edit(Edit),
    /// What became of an edit: it is saved, or why it is not.
    Edited(Result<(), String>),

    Ask(WindowCommand),
    Browse(&'static str),
    /// Shows a model's license before its download, and downloads it after that.
    ShowLicense(ModelRole, ModelLicense),
    DownloadLicensed(ModelRole),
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
    LoadWords,
    LoadLists,
    LoadApps,
    Edit(Edit),
    /// Writes a sample in a mode. The answer comes with the same number.
    Try {
        mode: ModeId,
        words: String,
        number: u64,
    },
    /// Tests a connected service. The answer comes with the same number.
    Test {
        id: ProviderId,
        number: u64,
    },
    Ask(WindowCommand),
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
}

/// The question before something is taken away.
#[derive(Debug, Clone, PartialEq)]
pub struct Confirm {
    pub title: String,
    pub about: String,
    /// The word on the button that does it.
    pub action: &'static str,
    pub edit: Edit,
    /// The sheet it was asked from.
    pub back: Option<Box<Sheet>>,
}

/// What is open over the page.
#[derive(Debug, Clone, PartialEq)]
pub enum Sheet {
    Fix(Fix),
    Word(WordSheet),
    Mode(ModeSheet),
    Try(TrySheet),
    Service(ServiceSheet),
    Confirm(Box<Confirm>),
    /// The license of a model, before its download.
    License(ModelRole, ModelLicense),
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
    pub sheet: Option<Sheet>,
    /// Why what the sheet asked for did not work.
    pub problem: Option<String>,
    /// The sheet waits for an answer.
    pub saving: bool,
    /// Something that did not work, until it is closed.
    pub failure: Option<Notice>,
    pub app_icons: HashMap<String, Option<Picture>>,
    pub words: Vec<VocabEntry>,
    pub words_read: Past,
    pub word_search: String,
    /// The models that can be downloaded.
    pub catalog: Vec<ModelSpec>,
    /// `None` until the models folder was read.
    pub installed: Option<Vec<InstalledModel>>,
    pub apps: Vec<AppContext>,
    /// Counts what is answered later, so that an answer to an older question is not shown.
    pub asked: u64,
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
            sheet: None,
            problem: None,
            saving: false,
            failure: None,
            app_icons: HashMap::new(),
            words: Vec::new(),
            words_read: Past::Loading,
            word_search: String::new(),
            // A catalog that cannot be read is a broken build, which the tests of its crate find.
            catalog: builtin_catalog().unwrap_or_default(),
            installed: None,
            apps: Vec::new(),
            asked: 0,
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

    /// Whether a model of this kind is here. A folder that was not read yet says nothing against it.
    pub fn has_model(&self, kind: ModelKind) -> bool {
        self.installed
            .as_ref()
            .is_none_or(|installed| installed.iter().any(|model| model.spec.kind == kind))
    }

    /// What a mode says that needs a language model, while none here follows its instructions.
    pub fn language_model_needed(&self, mode: &Mode) -> Option<&'static str> {
        let installed = self.installed.as_ref()?;
        copy::language_model_needed(LanguageModels::of(installed))
            .filter(|_| mode.needs_local_model())
    }

    pub fn open_sheet(&mut self, sheet: Sheet) {
        self.sheet = Some(sheet);
        self.problem = None;
        self.saving = false;
    }

    /// Asks for an edit from the open sheet, which stays until it is saved.
    pub fn save(&mut self, edit: Edit) -> Vec<Effect> {
        self.problem = None;
        self.saving = true;
        vec![Effect::Edit(edit)]
    }

    pub fn next_number(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    fn open(&mut self, open: Open) {
        self.open = open;
        self.raw = false;
    }

    pub fn update(&mut self, msg: Msg) -> Vec<Effect> {
        match msg {
            Msg::Go(page) => {
                self.sheet = None;
                self.problem = None;
                if self.page == page {
                    return Vec::new();
                }
                self.page = page;
                // Words from a password field that were opened are closed again.
                self.open(Open::Newest);
                let mut effects = vec![Effect::ToTop(PAGE_SCROLL)];
                if page == Page::Modes {
                    effects.push(Effect::LoadApps);
                }
                effects
            }
            Msg::Tab(tab) => {
                self.page = Page::Settings;
                self.tab = tab;
                vec![Effect::ToTop(PAGE_SCROLL)]
            }
            Msg::Host(host) => {
                // How long dictations are kept decides what History has.
                let same_history = host.settings.history == self.host.settings.history;
                // A model that has just come is one more to choose from.
                let model_came = host.models.came_since(&self.host.models);
                self.host = *host;
                let mut effects = Vec::new();
                if !same_history {
                    effects.push(self.load());
                }
                if model_came {
                    effects.push(Effect::LoadLists);
                }
                effects
            }
            Msg::Lists(lists, installed) => {
                self.lists = lists;
                self.installed = installed;
                Vec::new()
            }
            Msg::Apps(apps) => {
                self.apps = apps;
                Vec::new()
            }
            Msg::Words(words) => {
                match words {
                    Some(words) => {
                        self.words = words;
                        self.words_read = Past::Read;
                    }
                    None => self.words_read = Past::Unreadable,
                }
                Vec::new()
            }
            Msg::Typed(SEARCH_FIELD, words) => {
                self.search = words;
                self.limit = HISTORY_STEP;
                self.open(Open::Newest);
                vec![Effect::ToTop(PAGE_SCROLL), self.load()]
            }
            Msg::Typed(WORD_SEARCH_FIELD, words) => {
                self.word_search = words;
                vec![Effect::ToTop(PAGE_SCROLL)]
            }
            Msg::Typed(field, words) => {
                match &mut self.sheet {
                    Some(Sheet::Fix(fix)) => match field {
                        HEARD_FIELD => fix.heard = words,
                        _ => fix.meant = words,
                    },
                    Some(Sheet::Word(sheet)) => sheet.typed(field, words),
                    Some(Sheet::Mode(sheet)) => sheet.typed(field, words),
                    Some(Sheet::Try(sheet)) => sheet.typed(words),
                    Some(Sheet::Service(sheet)) => sheet.typed(field, words),
                    Some(Sheet::Confirm(_) | Sheet::License(..)) | None => {}
                }
                self.problem = None;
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
                self.copied = Some(id.clone());
                let shown = Duration::from_millis(duration_ms::CONFIRMATION);
                vec![Effect::After(shown, Msg::CopiedShown(id))]
            }
            Msg::CopiedShown(id) => {
                self.copied.take_if(|copied| *copied == id);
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
                self.open_sheet(Sheet::Fix(Fix {
                    id,
                    heard: String::new(),
                    meant: String::new(),
                }));
                vec![Effect::Focus(HEARD_FIELD)]
            }
            Msg::CloseSheet => {
                let back = match self.sheet.take() {
                    Some(Sheet::Confirm(confirm)) => confirm.back,
                    _ => None,
                };
                self.sheet = back.map(|sheet| *sheet);
                self.problem = None;
                self.saving = false;
                Vec::new()
            }
            Msg::Remember => self.remember(),
            Msg::Learned(Ok(())) => {
                self.saved();
                vec![Effect::LoadWords]
            }
            Msg::Learned(Err(why)) => {
                self.not_saved(why);
                Vec::new()
            }

            Msg::Word(msg) => self.on_word(msg),
            Msg::Mode(msg) => self.on_mode(msg),
            Msg::Service(msg) => self.on_service(msg),
            Msg::Confirm(confirm) => {
                self.open_sheet(Sheet::Confirm(confirm));
                Vec::new()
            }
            Msg::Edit(edit) => {
                if self.sheet.is_some() {
                    self.save(edit)
                } else {
                    vec![Effect::Edit(edit)]
                }
            }
            Msg::Edited(Ok(())) => {
                self.saved();
                vec![
                    Effect::Ask(WindowCommand::Refresh),
                    Effect::LoadWords,
                    Effect::LoadLists,
                ]
            }
            Msg::Edited(Err(why)) => {
                self.not_saved(why);
                Vec::new()
            }

            Msg::Ask(command) => vec![Effect::Ask(command)],
            Msg::ShowLicense(role, license) => {
                self.open_sheet(Sheet::License(role, license));
                Vec::new()
            }
            Msg::DownloadLicensed(role) => {
                self.sheet = None;
                vec![Effect::Ask(WindowCommand::Download(role))]
            }
            Msg::Browse(page) => vec![Effect::Browse(page)],
            Msg::Failed(why) => {
                self.not_saved(why);
                Vec::new()
            }
            Msg::CloseNotice => {
                self.failure = None;
                Vec::new()
            }
        }
    }

    /// Closes the sheet that waited for this. An edit from the page leaves an open one alone.
    fn saved(&mut self) {
        if std::mem::take(&mut self.saving) {
            self.sheet = None;
        }
    }

    fn not_saved(&mut self, why: String) {
        if std::mem::take(&mut self.saving) {
            self.problem = Some(why);
        } else {
            self.failure = Some(Notice::new(why));
        }
    }

    fn remember(&mut self) -> Vec<Effect> {
        let Some(Sheet::Fix(fix)) = &self.sheet else {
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
        let id = fix.id.clone();
        match edited {
            Some(edited) => {
                self.saving = true;
                vec![Effect::Learn { id, edited }]
            }
            None => {
                self.problem = Some(HISTORY_FIX_NOT_FOUND.to_owned());
                Vec::new()
            }
        }
    }
}

impl Msg {
    pub fn set(change: SettingChange) -> Self {
        Self::Ask(WindowCommand::Set(change))
    }
}

impl Fix {
    pub fn is_complete(&self) -> bool {
        let (heard, meant) = (self.heard.trim(), self.meant.trim());
        !heard.is_empty() && !meant.is_empty() && heard != meant
    }
}
