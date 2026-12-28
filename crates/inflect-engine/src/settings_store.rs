use crate::storage::{default_schema_version, read_json_if_exists, write_json_atomic};
use inflect_core::{
    Mode, ModeId, ModeKind, PolishBackend, ProviderId, Result, Settings, WarmPolicy,
};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Version 2 changed the default of `warm.preroll_ms` from 250 to 0. Every version 1 file
/// carries the old default, and no screen ever offered the setting, so it is reset on load.
/// Version 3 changed the default of `history.max_entries` from 1,000 to no limit, for the same
/// reasons, so a 1,000 saved before it is cleared on load.
/// Version 4 put Casual in Raw's place at the top of the mode list. A list saved before it loads
/// with Casual first and without Raw, and Raw selected moves to Casual (see
/// [`move_raw_to_casual`]). The version keeps Raw chosen after the change, which the CLI can
/// still do.
/// Version 5 adds Prompt to the end of the list, including lists saved by version 4 builds.
/// Version 6 adds `updates` (`channel` and `auto_check`). Older files load with the installed
/// build's channel and `auto_check` on through `#[serde(default)]`.
/// Version 7 changed the default of `smart_formatting` from off to on. Older files carry the old
/// default, so it is turned on once on load. A switch turned off after that stays off.
/// Version 8 made "automatic" the start value of `warm.unload_after_idle_secs`. Every file held
/// the old one, five minutes, whether or not the user ever saw it, so five minutes saved before
/// it becomes automatic. Any other choice stays, and so does five minutes chosen after it.
/// Version 9 made `live_words` start on. Every older file carries the old start value, chosen or
/// not, so it is turned on once. Turned off after that, it stays off.
/// Version 10 made word rules the start value of what writes Prompt. Every older file names the
/// built-in model there, chosen or not, so it changes once. A connected service stays, and so
/// does the built-in model chosen after it.
/// Version 11 made `gpt-6-luna` the default model of OpenAI, which shuts the old one down on
/// January 14, 2027. A service at OpenAI's own address that still has the old one gets the new one
/// once. So does one of Groq, whose old default has been gone since August 2026. Any other model
/// stays.
/// `spoken_language` and `read_screen` needed no version: a file without them gets their defaults.
pub const SETTINGS_SCHEMA_VERSION: u32 = 11;
const OLD_HISTORY_CAP: u32 = 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SettingsDocument {
    #[serde(default = "default_schema_version")]
    schema_version: u32,
    #[serde(flatten)]
    settings: Settings,
}

#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<Settings> {
        let Some(doc): Option<SettingsDocument> = read_json_if_exists(&self.path)? else {
            return Ok(Settings::default());
        };
        let mut settings = doc.settings;
        if doc.schema_version < 2 {
            settings.warm.preroll_ms = 0;
        }
        if doc.schema_version < 3 && settings.history.max_entries == Some(OLD_HISTORY_CAP) {
            settings.history.max_entries = None;
        }
        if doc.schema_version < 4 {
            move_raw_to_casual(&mut settings);
        }
        if doc.schema_version < 5 {
            let end = settings.modes.len();
            insert_missing_mode(&mut settings.modes, Mode::prompt(), end);
        }
        if doc.schema_version < 7 {
            settings.smart_formatting = true;
        }
        if doc.schema_version < 8
            && settings.warm.unload_after_idle_secs == Some(WarmPolicy::IDLE_SECS)
        {
            settings.warm.unload_after_idle_secs = Some(WarmPolicy::AUTOMATIC);
        }
        if doc.schema_version < 9 {
            settings.live_words = true;
        }
        if doc.schema_version < 10 {
            let built_in = PolishBackend::Llm(ProviderId::local());
            for mode in &mut settings.modes {
                if mode.kind == ModeKind::Prompt && mode.polish == built_in {
                    mode.polish = PolishBackend::Rules;
                }
            }
        }
        if doc.schema_version < 11 {
            for provider in &mut settings.providers {
                provider.kind.replace_shut_down_model();
            }
        }
        Ok(settings)
    }

    pub fn save(&self, settings: &Settings) -> Result<()> {
        let doc = SettingsDocument {
            schema_version: SETTINGS_SCHEMA_VERSION,
            settings: settings.clone(),
        };
        write_json_atomic(&self.path, &doc)
    }
}

/// Moves a mode list saved before version 4 from Raw to Casual. Modes are told apart by kind,
/// because a custom mode may hold the id "raw" or "casual". The built-in Raw leaves the list.
/// The built-in Casual joins it first, under the first of "casual", "casual-2", "casual-3"...
/// that no mode holds. A selection that was the built-in Raw becomes the built-in Casual. A
/// custom mode keeps its id, its name and its selection.
fn move_raw_to_casual(settings: &mut Settings) {
    let raw_selected = settings
        .find_mode(&settings.mode)
        .is_some_and(|mode| mode.kind == ModeKind::Raw);
    settings.modes.retain(|mode| mode.kind != ModeKind::Raw);
    let casual = insert_missing_mode(&mut settings.modes, Mode::casual(), 0);
    if raw_selected {
        settings.mode = casual;
    }
}

/// Match built-ins by kind. A custom mode can own the usual id and must keep it.
fn insert_missing_mode(modes: &mut Vec<Mode>, mut built_in: Mode, index: usize) -> ModeId {
    if let Some(existing) = modes.iter().find(|mode| mode.kind == built_in.kind) {
        return existing.id.clone();
    }
    let id = std::iter::once(built_in.id.clone())
        .chain((2..).map(|n| ModeId::new(format!("{}-{n}", built_in.id))))
        .find(|id| modes.iter().all(|mode| &mode.id != id))
        .expect("an unused id");
    built_in.id = id.clone();
    modes.insert(index, built_in);
    id
}
