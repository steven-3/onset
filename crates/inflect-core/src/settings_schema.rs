//! User-facing settings schema: one authoritative catalog of labels, help lines, types, defaults,
//! platform applicability, and typed by-id accessors shared by every platform shell and the CLI.

use crate::build_info::UpdateChannel;
use crate::copy::{
    ANSWERS_ABOUT, FIX_SLIPS_ABOUT, MODE_AUTO_ABOUT, OWN_VOICE_ABOUT, OWN_VOICE_ABOUT_IPHONE,
    PASTE_LAST_ABOUT, TALK_ABOUT, TALK_TO_ONSET,
};
use crate::error::{InflectError, Result};
use crate::ids::{ModeId, ModelId, ProviderId};
use crate::language::{ANY_LANGUAGE, is_language_choice};
use crate::settings::{Activation, HotkeyBinding, Settings, WarmPolicy};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingPlatform {
    MacOs,
    Windows,
    Linux,
    Ios,
}

impl SettingPlatform {
    pub const DESKTOP: &'static [Self] = &[Self::MacOs, Self::Windows, Self::Linux];
    pub const ALL: &'static [Self] = &[Self::MacOs, Self::Windows, Self::Linux, Self::Ios];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingGroup {
    Dictation,
    AppStyles,
    TextInsertion,
    StartupAndSound,
    Updates,
    History,
    Memory,
    Helper,
    Agenda,
    Talk,
}

impl SettingGroup {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dictation => "Dictation",
            Self::AppStyles => "App styles",
            Self::TextInsertion => "Text insertion",
            Self::StartupAndSound => "Startup and sound",
            Self::Updates => "Updates",
            Self::History => "History",
            Self::Memory => "Memory",
            Self::Helper => "T3 Code",
            Self::Agenda => "Calendar and reminders",
            Self::Talk => TALK_TO_ONSET,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingListSource {
    Microphones,
    SpeechModels,
    Languages,
    Modes,
    /// The connected language model services.
    Services,
}

impl SettingListSource {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Microphones => "microphones",
            Self::SpeechModels => "speech_models",
            Self::Languages => "languages",
            Self::Modes => "modes",
            Self::Services => "services",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingChoice {
    pub id: &'static str,
    pub label: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingKind {
    Switch,
    Choice {
        choices: &'static [SettingChoice],
    },
    Number {
        min: u32,
        max: u32,
        unit: &'static str,
        nullable: bool,
        none_label: Option<&'static str>,
        /// What the choice that leaves it to Onset is called, when there is one. Its value is
        /// [`WarmPolicy::AUTOMATIC`], outside `min` and `max`.
        automatic_label: Option<&'static str>,
    },
    Shortcut,
    PlatformList {
        source: SettingListSource,
        nullable: bool,
    },
}

impl SettingKind {
    pub fn cli_label(&self) -> String {
        match self {
            Self::Switch => "switch".to_owned(),
            Self::Choice { .. } => "choice".to_owned(),
            Self::Number { unit, .. } => format!("number({unit})"),
            Self::Shortcut => "shortcut".to_owned(),
            Self::PlatformList { source, .. } => format!("list({})", source.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingValue {
    Bool(bool),
    Choice(String),
    Number(Option<u32>),
    Shortcut(HotkeyBinding),
    ListItem(Option<String>),
}

impl SettingValue {
    pub fn format_cli(&self) -> String {
        match self {
            Self::Bool(v) => v.to_string(),
            Self::Choice(v) => v.clone(),
            Self::Number(Some(WarmPolicy::AUTOMATIC)) => "automatic".to_owned(),
            Self::Number(Some(v)) => v.to_string(),
            Self::Number(None) => "none".to_owned(),
            Self::Shortcut(binding) => binding.to_string(),
            Self::ListItem(Some(v)) => v.clone(),
            Self::ListItem(None) => "none".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingDescriptor {
    pub id: &'static str,
    pub group: SettingGroup,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: SettingKind,
    pub default: SettingValue,
    pub platforms: &'static [SettingPlatform],
}

impl SettingDescriptor {
    /// The help line as `platform` words it. `help` names the Mac and its app styles.
    pub fn help_on(&self, platform: SettingPlatform) -> &'static str {
        match (platform, self.id) {
            (SettingPlatform::Ios, "mode") => "How Onset writes what you say.",
            (SettingPlatform::Ios, "own_voice") => OWN_VOICE_ABOUT_IPHONE,
            (SettingPlatform::Windows, "mode") => {
                "The mode for every app that has no style of its own."
            }
            (SettingPlatform::Ios, "history.enabled" | "history.retention_days") => {
                "Your history is stored on this iPhone."
            }
            (SettingPlatform::Windows, "history.enabled" | "history.retention_days") => {
                "Your history is stored on this PC."
            }
            (SettingPlatform::Windows, "read_screen") => {
                "Spells names the way your window shows them, except in browsers. What Onset reads never leaves this PC."
            }
            (SettingPlatform::Windows, "app_styles.enabled") => {
                "Mail, chat and code apps get their own style. Other apps use your selected mode."
            }
            _ => self.help,
        }
    }

    /// Whether the label says it all, so that a row shows no help line. The line is still read
    /// out by a screen reader.
    pub fn label_is_enough(&self) -> bool {
        matches!(
            self.id,
            "mic_device"
                | "speech_model"
                | "mode"
                | "paste.paste_at_cursor"
                | "paste.restore_clipboard"
                | "launch_at_login"
                | "sounds"
                | "history.enabled"
        )
    }
}

/// The words of a setting that only the iPhone has. `id` is the key the app keeps its value under,
/// where the keyboard can read it. `Settings` is the desktop's settings file, so it has no field
/// for it, and `inflect config` does not list it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IosSetting {
    pub id: &'static str,
    pub label: &'static str,
    pub help: &'static str,
}

pub const IOS_SETTINGS: &[IosSetting] = &[
    IosSetting {
        id: "keyboard_opens_as",
        label: "Size when it opens",
        help: "Compact is the talk bar and a few keys. Full adds the letters.",
    },
    IosSetting {
        id: "live_words_in_field",
        label: "Words appear while you talk",
        help: "They show in the text field and are cleaned up when you stop. Off, they show in the bar.",
    },
    IosSetting {
        id: "auto_correction",
        label: "Auto-correction",
        help: "Space and punctuation correct the word you typed. Off, it stays as typed and corrections are only suggested.",
    },
    IosSetting {
        id: "auto_capitalization",
        label: "Auto-capitalization",
        help: "Turns on Shift when the keyboard opens and at the start of each sentence.",
    },
    IosSetting {
        id: "key_clicks",
        label: "Key clicks",
        help: "Apple's sounds for the keys. They are silent while your iPhone's own keyboard sounds are off.",
    },
    IosSetting {
        id: "haptics",
        label: "Haptics",
        help: "A tap in your hand for each key, when Onset starts listening and when your text is in.",
    },
    IosSetting {
        id: "swipe_to_type",
        label: "Swipe to type",
        help: "Slide from letter to letter to write a word.",
    },
    IosSetting {
        id: "stay_ready_minutes",
        label: "Stay ready after a dictation",
        help: "While it is ready, iOS shows the orange dot. Nothing is recorded until you tap Dictate.",
    },
    IosSetting {
        id: "language",
        label: "Language",
        help: "The language you speak.",
    },
    IosSetting {
        id: "rewrite_with_apple_intelligence",
        label: "Rewrite with Apple Intelligence",
        help: "Improves Professional. Your words stay on this iPhone.",
    },
];

/// A field on `Settings` intentionally omitted from the user-facing settings catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NonUserFacingSetting {
    pub id: &'static str,
    pub reason: &'static str,
}

pub const NON_USER_FACING_SETTINGS: &[NonUserFacingSetting] = &[
    NonUserFacingSetting {
        id: "modes",
        reason: "List of built-in and custom modes managed on the Modes screen and via `inflect modes`.",
    },
    NonUserFacingSetting {
        id: "providers",
        reason: "List of language-model providers managed on the Models screen.",
    },
    NonUserFacingSetting {
        id: "mode_for_other_apps",
        reason: "The mode Auto had for all other apps, kept while one mode is picked for every app.",
    },
    NonUserFacingSetting {
        id: "app_styles.changed",
        reason: "Per-rule overrides for built-in app style groups, edited in the list of apps in Modes.",
    },
    NonUserFacingSetting {
        id: "app_styles.added",
        reason: "User-added per-app style rules, edited via Add an app.",
    },
    NonUserFacingSetting {
        id: "llm_timeout_ms",
        reason: "Advanced language-model deadline tuning knob, exposed only through `inflect config`.",
    },
    NonUserFacingSetting {
        id: "warm.preroll_ms",
        reason: "Advanced audio pre-roll buffer, exposed only through `inflect config`; non-zero holds the microphone open.",
    },
    NonUserFacingSetting {
        id: "history.max_entries",
        reason: "Advanced history entry cap, exposed only through `inflect config`; History defaults to no limit.",
    },
    NonUserFacingSetting {
        id: "helper.servers",
        reason: "The connected T3 Code machines, added and removed under T3 Code in Settings.",
    },
    NonUserFacingSetting {
        id: "helper.web_search",
        reason: "The connected web search, set and removed with its key under Web search on the Buddy page.",
    },
    NonUserFacingSetting {
        id: "helper.tools",
        reason: "The connected servers with tools, added and removed under Tools on the Buddy page.",
    },
    NonUserFacingSetting {
        id: "helper.weather_place",
        reason: "The place for the weather, kept when the user names one and forgotten with a button on the Buddy page.",
    },
    NonUserFacingSetting {
        id: "helper.told",
        reason: "What was told from the calendar and the reminders, kept so that a new start does not tell it again.",
    },
    NonUserFacingSetting {
        id: "helper.timers",
        reason: "The timers that Buddy keeps, set and stopped by talking to him.",
    },
];

const ACTIVATION_CHOICES: &[SettingChoice] = &[
    SettingChoice {
        id: "hold",
        label: "Hold to dictate",
    },
    SettingChoice {
        id: "toggle",
        label: "Toggle",
    },
    SettingChoice {
        id: "hold_and_double_tap",
        label: "Hold and double-tap",
    },
];

const DELIVERY_CHOICES: &[SettingChoice] = &[
    SettingChoice {
        id: "true",
        label: "Paste at cursor",
    },
    SettingChoice {
        id: "false",
        label: "Clipboard only",
    },
];

const UPDATE_CHANNEL_CHOICES: &[SettingChoice] = &[
    SettingChoice {
        id: "stable",
        label: "Stable",
    },
    SettingChoice {
        id: "nightly",
        label: "Nightly",
    },
];

/// Every user-facing setting `Settings` holds, in display order. Labels and help lines match the
/// Mac Settings page.
pub fn setting_descriptors() -> Vec<SettingDescriptor> {
    let defaults = Settings::default();
    vec![
        SettingDescriptor {
            id: "hotkey",
            group: SettingGroup::Dictation,
            label: "Hold to dictate",
            help: "Release to insert text. Esc cancels.",
            kind: SettingKind::Shortcut,
            default: SettingValue::Shortcut(defaults.hotkey),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "activation",
            group: SettingGroup::Dictation,
            label: "Double-tap for hands-free",
            help: "Press the shortcut again to finish.",
            kind: SettingKind::Choice {
                choices: ACTIVATION_CHOICES,
            },
            default: SettingValue::Choice(activation_to_id(defaults.activation).to_owned()),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "smart_formatting",
            group: SettingGroup::Dictation,
            label: "Smart formatting",
            help: "Writes lists line by line, numbers as figures, and quotes the way you meant them.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.smart_formatting),
            platforms: SettingPlatform::ALL,
        },
        SettingDescriptor {
            id: "fix_slips",
            group: SettingGroup::Dictation,
            label: "Fix my slips",
            help: FIX_SLIPS_ABOUT,
            kind: SettingKind::PlatformList {
                source: SettingListSource::Services,
                nullable: true,
            },
            default: SettingValue::ListItem(defaults.fix_slips.map(|id| id.0)),
            platforms: &[SettingPlatform::MacOs, SettingPlatform::Windows],
        },
        SettingDescriptor {
            id: "learn_from_edits",
            group: SettingGroup::Dictation,
            label: "Learn from your corrections",
            help: "Fix a name right after Onset types it, and Onset spells it your way from then on.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.learn_from_edits),
            // Linux follows once it reads the text field after a paste.
            platforms: &[
                SettingPlatform::MacOs,
                SettingPlatform::Windows,
                SettingPlatform::Ios,
            ],
        },
        SettingDescriptor {
            id: "read_screen",
            group: SettingGroup::Dictation,
            label: "Use names from your screen",
            help: "Spells names the way your window shows them. What Onset reads never leaves this Mac.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.read_screen),
            // Linux follows once it reads windows.
            platforms: &[SettingPlatform::MacOs, SettingPlatform::Windows],
        },
        SettingDescriptor {
            id: "live_words",
            group: SettingGroup::Dictation,
            label: "Show words as you talk",
            help: "Shows each word right away. Turned off, pasting can be a moment faster.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.live_words),
            // The Windows bar shows no words yet, so there the switch would do nothing.
            platforms: &[SettingPlatform::MacOs, SettingPlatform::Linux],
        },
        SettingDescriptor {
            id: "own_voice",
            group: SettingGroup::Dictation,
            label: "Write only my voice",
            help: OWN_VOICE_ABOUT,
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.own_voice),
            platforms: &[
                SettingPlatform::MacOs,
                SettingPlatform::Windows,
                SettingPlatform::Ios,
            ],
        },
        SettingDescriptor {
            id: "mic_device",
            group: SettingGroup::Dictation,
            label: "Microphone",
            help: "Input device used while dictating.",
            kind: SettingKind::PlatformList {
                source: SettingListSource::Microphones,
                nullable: true,
            },
            default: SettingValue::ListItem(defaults.mic_device),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "speech_model",
            group: SettingGroup::Dictation,
            label: "Speech model",
            help: "Local speech recognition model used for dictation.",
            kind: SettingKind::PlatformList {
                source: SettingListSource::SpeechModels,
                nullable: true,
            },
            default: SettingValue::ListItem(defaults.speech_model.map(|id| id.0)),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "spoken_language",
            group: SettingGroup::Dictation,
            label: "Language",
            help: "The language you speak, so Onset does not have to guess it.",
            kind: SettingKind::PlatformList {
                source: SettingListSource::Languages,
                nullable: true,
            },
            default: SettingValue::ListItem(defaults.spoken_language),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "mode",
            group: SettingGroup::Dictation,
            label: "Mode",
            help: "The mode for every app. On Auto, the mode for all other apps.",
            kind: SettingKind::PlatformList {
                source: SettingListSource::Modes,
                nullable: false,
            },
            default: SettingValue::ListItem(Some(defaults.mode.0)),
            platforms: SettingPlatform::ALL,
        },
        SettingDescriptor {
            id: "app_styles.enabled",
            group: SettingGroup::AppStyles,
            label: "Write for the app",
            // On the Mac this is the mode Auto. Windows still has a switch.
            help: MODE_AUTO_ABOUT,
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.app_styles.enabled),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "paste.paste_at_cursor",
            group: SettingGroup::TextInsertion,
            label: "After dictation",
            help: "Paste dictated text at the cursor or copy it to the clipboard.",
            kind: SettingKind::Choice {
                choices: DELIVERY_CHOICES,
            },
            default: SettingValue::Choice(defaults.paste.paste_at_cursor.to_string()),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "paste.restore_clipboard",
            group: SettingGroup::TextInsertion,
            label: "Restore previous clipboard",
            help: "Put the previous clipboard back after pasting.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.paste.restore_clipboard),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "paste_last.enabled",
            group: SettingGroup::TextInsertion,
            label: "Paste last dictation",
            help: PASTE_LAST_ABOUT,
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.paste_last.enabled),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "paste_last.shortcut",
            group: SettingGroup::TextInsertion,
            label: "Shortcut for last dictation",
            help: "Works while Paste last dictation is on.",
            kind: SettingKind::Shortcut,
            default: SettingValue::Shortcut(defaults.paste_last.shortcut),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "launch_at_login",
            group: SettingGroup::StartupAndSound,
            label: "Launch at login",
            help: "Start Onset automatically when you sign in.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.launch_at_login),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "sounds",
            group: SettingGroup::StartupAndSound,
            label: "Play sounds when recording starts and stops",
            help: "Play a short tone when recording begins and ends.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.sounds),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "updates.channel",
            group: SettingGroup::Updates,
            label: "Release channel",
            help: "Stable is tested. Nightly gets new features first and may have bugs.",
            kind: SettingKind::Choice {
                choices: UPDATE_CHANNEL_CHOICES,
            },
            default: SettingValue::Choice(defaults.updates.channel.as_str().to_owned()),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "updates.auto_check",
            group: SettingGroup::Updates,
            label: "Check automatically",
            help: "Looks for a new version in the background: every 15 minutes on Nightly, once a day on Stable.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.updates.auto_check),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "history.enabled",
            group: SettingGroup::History,
            label: "Save history",
            help: "Your history is stored on this Mac.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.history.enabled),
            platforms: SettingPlatform::ALL,
        },
        SettingDescriptor {
            id: "history.retention_days",
            group: SettingGroup::History,
            label: "Keep dictations for",
            help: "Your history is stored on this Mac.",
            kind: SettingKind::Number {
                min: 0,
                max: 3650,
                unit: "days",
                nullable: true,
                none_label: Some("Forever"),
                automatic_label: None,
            },
            default: SettingValue::Number(defaults.history.retention_days),
            platforms: SettingPlatform::ALL,
        },
        SettingDescriptor {
            id: "warm.unload_after_idle_secs",
            group: SettingGroup::Memory,
            label: "Unload after",
            help: "Automatic keeps models ready while your computer has memory to spare.",
            kind: SettingKind::Number {
                min: 0,
                max: 86_400,
                unit: "seconds",
                nullable: true,
                none_label: Some("Keep loaded"),
                automatic_label: Some("Automatic"),
            },
            default: SettingValue::Number(defaults.warm.unload_after_idle_secs),
            platforms: SettingPlatform::DESKTOP,
        },
        SettingDescriptor {
            id: "helper.waiting",
            group: SettingGroup::Helper,
            label: "When an agent waits for me",
            help: "Shows its question. The menu keeps it until it is answered.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.waiting),
            // Windows gets them with its own part of the helper.
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.finished",
            group: SettingGroup::Helper,
            label: "When an agent has finished",
            help: "Shows its name for a moment.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.finished),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.failed",
            group: SettingGroup::Helper,
            label: "When an agent has failed",
            help: "Shows its name for a moment.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.failed),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.read_threads",
            group: SettingGroup::Helper,
            label: "Summarize threads",
            help: "Sends the last messages of a thread you ask about to the service that answers your questions.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.read_threads),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.write_threads",
            group: SettingGroup::Helper,
            label: "Let Buddy answer threads",
            help: "You see every message first and press Send. T3 Code asks in your browser: pick Full access there, or Buddy cannot write to most threads.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.write_threads),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.calendar",
            group: SettingGroup::Agenda,
            label: "Calendar",
            help: "Reads the calendars of this Mac and shows what is coming up in the menu.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.calendar),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.events",
            group: SettingGroup::Agenda,
            label: "Before an event starts",
            help: "Ten minutes before, or in time to get to its place.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.events),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.flights",
            group: SettingGroup::Agenda,
            label: "Some hours before a flight",
            help: "When the title of an event names a flight.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.flights),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.evening",
            group: SettingGroup::Agenda,
            label: "The evening before an early start",
            help: "Once, when something starts before ten the next morning, or there is a flight.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.evening),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.reminders",
            group: SettingGroup::Agenda,
            label: "Reminders",
            help: "Reads the reminders of this Mac and shows what is coming up in the menu.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.reminders),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.due",
            group: SettingGroup::Agenda,
            label: "When a reminder is due",
            help: "At its time, with Done and Later.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.due),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.today",
            group: SettingGroup::Agenda,
            label: "In the morning, what is due today",
            help: "Once, for reminders without a time.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.today),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.brief",
            group: SettingGroup::Agenda,
            label: "Morning brief",
            help: "Once, when you first use the Mac: your day, what to leave for, and the weather where you last asked for it.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.brief),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.talk",
            group: SettingGroup::Talk,
            label: TALK_TO_ONSET,
            help: TALK_ABOUT,
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.talk),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.talk_shortcut",
            group: SettingGroup::Talk,
            label: "Shortcut to talk to Buddy",
            help: "Hold it, say what you need, and let go.",
            kind: SettingKind::Shortcut,
            default: SettingValue::Shortcut(defaults.helper.talk_shortcut),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.answers",
            group: SettingGroup::Talk,
            label: "Answer questions",
            help: ANSWERS_ABOUT,
            kind: SettingKind::PlatformList {
                source: SettingListSource::Services,
                nullable: true,
            },
            default: SettingValue::ListItem(defaults.helper.answers.map(|id| id.0)),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.read_window",
            group: SettingGroup::Talk,
            label: "See the window in front",
            help: "Ask about what is on your screen, or have the text you select rewritten. Buddy then sends the text of that window, or your selection, along, without passwords and codes, and never from private windows.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.read_window),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.keep_talks",
            group: SettingGroup::Talk,
            label: "Save conversations",
            help: "Keeps what you say to Buddy and what he answers in a file on this Mac, until you delete it. An answer can repeat what he looked at, such as your calendar or a window.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.keep_talks),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.serves",
            group: SettingGroup::Talk,
            label: "Let other apps use Buddy",
            help: "Claude Code, Codex and other apps on this Mac can show you a card, ask you something, and add a reminder. Buddy does nothing else for them.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.serves),
            platforms: &[SettingPlatform::MacOs],
        },
        SettingDescriptor {
            id: "helper.serves_day",
            group: SettingGroup::Talk,
            label: "Let them see your day",
            help: "The same apps can read the titles and times of your events and reminders for the next two weeks.",
            kind: SettingKind::Switch,
            default: SettingValue::Bool(defaults.helper.serves_day),
            platforms: &[SettingPlatform::MacOs],
        },
    ]
}

pub fn setting_descriptor(id: &str) -> Option<SettingDescriptor> {
    setting_descriptors().into_iter().find(|desc| desc.id == id)
}

pub fn get_setting(settings: &Settings, id: &str) -> Result<SettingValue> {
    let value = match id {
        "hotkey" => SettingValue::Shortcut(settings.hotkey.clone()),
        "activation" => SettingValue::Choice(activation_to_id(settings.activation).to_owned()),
        "smart_formatting" => SettingValue::Bool(settings.smart_formatting),
        "fix_slips" => SettingValue::ListItem(settings.fix_slips.as_ref().map(|id| id.0.clone())),
        "learn_from_edits" => SettingValue::Bool(settings.learn_from_edits),
        "read_screen" => SettingValue::Bool(settings.read_screen),
        "live_words" => SettingValue::Bool(settings.live_words),
        "own_voice" => SettingValue::Bool(settings.own_voice),
        "mic_device" => SettingValue::ListItem(settings.mic_device.clone()),
        "speech_model" => {
            SettingValue::ListItem(settings.speech_model.as_ref().map(|m| m.0.clone()))
        }
        "spoken_language" => SettingValue::ListItem(settings.spoken_language.clone()),
        "mode" => SettingValue::ListItem(Some(settings.mode.0.clone())),
        "app_styles.enabled" => SettingValue::Bool(settings.app_styles.enabled),
        "paste.paste_at_cursor" => SettingValue::Choice(settings.paste.paste_at_cursor.to_string()),
        "paste.restore_clipboard" => SettingValue::Bool(settings.paste.restore_clipboard),
        "paste_last.enabled" => SettingValue::Bool(settings.paste_last.enabled),
        "paste_last.shortcut" => SettingValue::Shortcut(settings.paste_last.shortcut.clone()),
        "launch_at_login" => SettingValue::Bool(settings.launch_at_login),
        "sounds" => SettingValue::Bool(settings.sounds),
        "updates.channel" => SettingValue::Choice(settings.updates.channel.as_str().to_owned()),
        "updates.auto_check" => SettingValue::Bool(settings.updates.auto_check),
        "history.enabled" => SettingValue::Bool(settings.history.enabled),
        "history.retention_days" => SettingValue::Number(settings.history.retention_days),
        "warm.unload_after_idle_secs" => SettingValue::Number(settings.warm.unload_after_idle_secs),
        "helper.waiting" => SettingValue::Bool(settings.helper.waiting),
        "helper.finished" => SettingValue::Bool(settings.helper.finished),
        "helper.failed" => SettingValue::Bool(settings.helper.failed),
        "helper.read_threads" => SettingValue::Bool(settings.helper.read_threads),
        "helper.write_threads" => SettingValue::Bool(settings.helper.write_threads),
        "helper.read_window" => SettingValue::Bool(settings.helper.read_window),
        "helper.calendar" => SettingValue::Bool(settings.helper.calendar),
        "helper.events" => SettingValue::Bool(settings.helper.events),
        "helper.flights" => SettingValue::Bool(settings.helper.flights),
        "helper.evening" => SettingValue::Bool(settings.helper.evening),
        "helper.reminders" => SettingValue::Bool(settings.helper.reminders),
        "helper.due" => SettingValue::Bool(settings.helper.due),
        "helper.today" => SettingValue::Bool(settings.helper.today),
        "helper.brief" => SettingValue::Bool(settings.helper.brief),
        "helper.keep_talks" => SettingValue::Bool(settings.helper.keep_talks),
        "helper.serves" => SettingValue::Bool(settings.helper.serves),
        "helper.serves_day" => SettingValue::Bool(settings.helper.serves_day),
        "helper.talk" => SettingValue::Bool(settings.helper.talk),
        "helper.talk_shortcut" => SettingValue::Shortcut(settings.helper.talk_shortcut.clone()),
        "helper.answers" => {
            SettingValue::ListItem(settings.helper.answers.as_ref().map(|id| id.0.clone()))
        }
        _ => return Err(InflectError::Io(format!("unknown setting id: {id}"))),
    };
    Ok(value)
}

pub fn set_setting(settings: &mut Settings, id: &str, value: SettingValue) -> Result<()> {
    let desc = setting_descriptor(id)
        .ok_or_else(|| InflectError::Io(format!("unknown setting id: {id}")))?;

    match (&desc.kind, &value) {
        (SettingKind::Switch, SettingValue::Bool(_)) => {}
        (SettingKind::Choice { choices }, SettingValue::Choice(chosen)) => {
            if !choices.iter().any(|c| c.id == chosen) {
                let allowed = choices.iter().map(|c| c.id).collect::<Vec<_>>().join(", ");
                return Err(InflectError::Io(format!(
                    "invalid choice '{chosen}' for {id} (expected one of: {allowed})"
                )));
            }
        }
        (
            SettingKind::Number {
                min,
                max,
                nullable,
                automatic_label,
                ..
            },
            SettingValue::Number(num),
        ) => match num {
            Some(WarmPolicy::AUTOMATIC) if automatic_label.is_some() => {}
            None if !nullable => {
                return Err(InflectError::Io(format!("setting {id} requires a number")));
            }
            Some(n) if n < min || n > max => {
                return Err(InflectError::Io(format!(
                    "value {n} out of range for {id} ({min}..={max})"
                )));
            }
            _ => {}
        },
        (SettingKind::Shortcut, SettingValue::Shortcut(binding)) => {
            binding
                .validate()
                .map_err(|err| InflectError::Io(format!("invalid hotkey '{binding}': {err}")))?;
        }
        (SettingKind::PlatformList { nullable, .. }, SettingValue::ListItem(item)) => {
            if !nullable && item.as_deref().is_none_or(|s| s.trim().is_empty()) {
                return Err(InflectError::Io(format!("setting {id} requires a value")));
            }
        }
        _ => {
            return Err(InflectError::Io(format!(
                "wrong value type for setting {id} (expected {})",
                desc.kind.cli_label()
            )));
        }
    }

    match (id, value) {
        ("hotkey", SettingValue::Shortcut(binding)) => {
            change_shortcuts(settings, |settings| settings.hotkey = binding)?;
        }
        ("activation", SettingValue::Choice(v)) => {
            settings.activation = match v.as_str() {
                "hold" => Activation::Hold,
                "toggle" => Activation::Toggle,
                "hold_and_double_tap" => Activation::HoldAndDoubleTap,
                _ => unreachable!("validated above"),
            };
        }
        ("smart_formatting", SettingValue::Bool(v)) => settings.smart_formatting = v,
        ("fix_slips", SettingValue::ListItem(v)) => {
            settings.fix_slips = connected_service(settings, v)?;
        }
        ("learn_from_edits", SettingValue::Bool(v)) => settings.learn_from_edits = v,
        ("read_screen", SettingValue::Bool(v)) => settings.read_screen = v,
        ("live_words", SettingValue::Bool(v)) => settings.live_words = v,
        ("own_voice", SettingValue::Bool(v)) => settings.own_voice = v,
        ("mic_device", SettingValue::ListItem(v)) => settings.mic_device = v,
        ("speech_model", SettingValue::ListItem(v)) => {
            settings.speech_model = v.map(ModelId::new);
        }
        ("spoken_language", SettingValue::ListItem(v)) => {
            if let Some(v) = v.as_deref().filter(|v| !is_language_choice(v)) {
                return Err(InflectError::Io(format!(
                    "unknown language '{v}' (expected a code such as en, or {ANY_LANGUAGE})"
                )));
            }
            settings.spoken_language = v;
        }
        ("mode", SettingValue::ListItem(Some(v))) => {
            let mode_id = ModeId::new(v.clone());
            if settings.find_mode(&mode_id).is_none() {
                return Err(InflectError::Io(format!("unknown mode: {v}")));
            }
            settings.mode = mode_id;
        }
        ("app_styles.enabled", SettingValue::Bool(v)) => settings.app_styles.enabled = v,
        ("paste.paste_at_cursor", SettingValue::Choice(v)) => {
            settings.paste.paste_at_cursor = v == "true";
        }
        ("paste.restore_clipboard", SettingValue::Bool(v)) => settings.paste.restore_clipboard = v,
        ("paste_last.enabled", SettingValue::Bool(v)) => {
            change_shortcuts(settings, |settings| settings.paste_last.enabled = v)?;
        }
        ("paste_last.shortcut", SettingValue::Shortcut(binding)) => {
            change_shortcuts(settings, |settings| settings.paste_last.shortcut = binding)?;
        }
        ("launch_at_login", SettingValue::Bool(v)) => settings.launch_at_login = v,
        ("sounds", SettingValue::Bool(v)) => settings.sounds = v,
        ("updates.channel", SettingValue::Choice(v)) => {
            settings.updates.channel = UpdateChannel::parse(&v).expect("validated above");
        }
        ("updates.auto_check", SettingValue::Bool(v)) => settings.updates.auto_check = v,
        ("history.enabled", SettingValue::Bool(v)) => settings.history.enabled = v,
        ("history.retention_days", SettingValue::Number(v)) => settings.history.retention_days = v,
        ("warm.unload_after_idle_secs", SettingValue::Number(v)) => {
            settings.warm.unload_after_idle_secs = v;
        }
        ("helper.waiting", SettingValue::Bool(v)) => settings.helper.waiting = v,
        ("helper.finished", SettingValue::Bool(v)) => settings.helper.finished = v,
        ("helper.failed", SettingValue::Bool(v)) => settings.helper.failed = v,
        ("helper.read_threads", SettingValue::Bool(v)) => settings.helper.read_threads = v,
        ("helper.write_threads", SettingValue::Bool(v)) => settings.helper.write_threads = v,
        ("helper.read_window", SettingValue::Bool(v)) => settings.helper.read_window = v,
        ("helper.calendar", SettingValue::Bool(v)) => settings.helper.calendar = v,
        ("helper.events", SettingValue::Bool(v)) => settings.helper.events = v,
        ("helper.flights", SettingValue::Bool(v)) => settings.helper.flights = v,
        ("helper.evening", SettingValue::Bool(v)) => settings.helper.evening = v,
        ("helper.reminders", SettingValue::Bool(v)) => settings.helper.reminders = v,
        ("helper.due", SettingValue::Bool(v)) => settings.helper.due = v,
        ("helper.today", SettingValue::Bool(v)) => settings.helper.today = v,
        ("helper.brief", SettingValue::Bool(v)) => settings.helper.brief = v,
        ("helper.keep_talks", SettingValue::Bool(v)) => settings.helper.keep_talks = v,
        ("helper.serves", SettingValue::Bool(v)) => settings.helper.serves = v,
        ("helper.serves_day", SettingValue::Bool(v)) => settings.helper.serves_day = v,
        ("helper.talk", SettingValue::Bool(v)) => {
            change_shortcuts(settings, |settings| {
                settings.helper.talk = v;
                settings.free_talk_shortcut();
            })?;
        }
        ("helper.talk_shortcut", SettingValue::Shortcut(binding)) => {
            change_shortcuts(settings, |settings| settings.helper.talk_shortcut = binding)?;
        }
        ("helper.answers", SettingValue::ListItem(v)) => {
            settings.helper.answers = connected_service(settings, v)?;
        }
        _ => unreachable!("all described ids handled"),
    }
    Ok(())
}

fn connected_service(settings: &Settings, id: Option<String>) -> Result<Option<ProviderId>> {
    let id = id.map(ProviderId::new);
    match &id {
        Some(id) if !settings.is_a_service(id) => Err(InflectError::Io(format!(
            "{id} is not a connected service. Connect one in Models first"
        ))),
        _ => Ok(id),
    }
}

/// Makes `change`, unless two shortcuts would then clash.
fn change_shortcuts(settings: &mut Settings, change: impl FnOnce(&mut Settings)) -> Result<()> {
    let mut changed = settings.clone();
    change(&mut changed);
    changed
        .check_shortcuts()
        .map_err(|why| InflectError::Io(why.to_owned()))?;
    *settings = changed;
    Ok(())
}

fn activation_to_id(activation: Activation) -> &'static str {
    match activation {
        Activation::Hold => "hold",
        Activation::Toggle => "toggle",
        Activation::HoldAndDoubleTap => "hold_and_double_tap",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeSet;

    /// Collect every leaf key from the serialized form of `Settings::default()`.
    /// Nested settings structs recurse so adding any field to `Settings` or a nested
    /// struct exposes a new leaf key. Atomic value objects (`Shortcut` settings like
    /// `hotkey`) stop recursion at the setting itself.
    fn collect_leaf_keys(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
        let is_atomic_object = setting_descriptor(prefix)
            .is_some_and(|desc| matches!(desc.kind, SettingKind::Shortcut));
        if is_atomic_object {
            out.insert(prefix.to_owned());
            return;
        }
        match value {
            Value::Object(map) => {
                if map.is_empty() && !prefix.is_empty() {
                    out.insert(prefix.to_owned());
                    return;
                }
                for (key, child) in map {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    collect_leaf_keys(child, &path, out);
                }
            }
            _ => {
                if !prefix.is_empty() {
                    out.insert(prefix.to_owned());
                }
            }
        }
    }

    #[test]
    fn every_settings_field_is_described_or_explicitly_non_user_facing() {
        let raw = serde_json::to_value(Settings::default()).expect("serialize default settings");
        let mut leaves = BTreeSet::new();
        collect_leaf_keys(&raw, "", &mut leaves);

        let descriptors = setting_descriptors();
        let mut described = BTreeSet::new();
        for desc in &descriptors {
            assert!(
                described.insert(desc.id.to_owned()),
                "duplicate setting descriptor id: {}",
                desc.id
            );
            assert!(!desc.label.trim().is_empty(), "empty label for {}", desc.id);
            assert!(
                !desc.help.trim().is_empty(),
                "empty help text for {}",
                desc.id
            );
            assert!(
                !desc.platforms.is_empty(),
                "no platforms listed for {}",
                desc.id
            );
        }

        let mut internal = BTreeSet::new();
        for item in NON_USER_FACING_SETTINGS {
            assert!(
                internal.insert(item.id.to_owned()),
                "duplicate non-user-facing setting id: {}",
                item.id
            );
            assert!(
                !item.reason.trim().is_empty(),
                "missing reason for non-user-facing setting {}",
                item.id
            );
        }

        let overlap: Vec<_> = described.intersection(&internal).cloned().collect();
        assert!(
            overlap.is_empty(),
            "settings listed as both user-facing and non-user-facing: {overlap:?}"
        );

        let accounted: BTreeSet<String> = described.union(&internal).cloned().collect();
        let undocumented: Vec<_> = leaves.difference(&accounted).cloned().collect();
        assert!(
            undocumented.is_empty(),
            "Settings fields missing from setting_descriptors() or NON_USER_FACING_SETTINGS: {undocumented:?}"
        );

        let stale: Vec<_> = accounted.difference(&leaves).cloned().collect();
        assert!(
            stale.is_empty(),
            "Schema entries that do not match any Settings field: {stale:?}"
        );
    }

    #[test]
    fn every_descriptor_default_matches_get_setting_on_defaults_and_round_trips() {
        let defaults = Settings::default();
        for desc in setting_descriptors() {
            let current = get_setting(&defaults, desc.id)
                .unwrap_or_else(|err| panic!("get_setting({}) failed: {err}", desc.id));
            assert_eq!(
                current, desc.default,
                "descriptor default disagrees with Settings::default() for {}",
                desc.id
            );

            let mut edited = defaults.clone();
            let alternate = match &desc.kind {
                SettingKind::Switch => match current {
                    SettingValue::Bool(b) => SettingValue::Bool(!b),
                    _ => panic!("switch default must be Bool"),
                },
                SettingKind::Choice { choices } => {
                    let next = choices
                        .iter()
                        .find(|c| SettingValue::Choice(c.id.to_owned()) != current)
                        .expect("at least two choices");
                    SettingValue::Choice(next.id.to_owned())
                }
                SettingKind::Number { min, max, .. } => {
                    let probe = if current == SettingValue::Number(Some(*min)) {
                        (*min + 1).min(*max)
                    } else {
                        *min
                    };
                    SettingValue::Number(Some(probe))
                }
                SettingKind::Shortcut => {
                    SettingValue::Shortcut(HotkeyBinding::parse("Control+Option+Space").unwrap())
                }
                SettingKind::PlatformList { source, .. } => match source {
                    SettingListSource::Modes => SettingValue::ListItem(Some("casual".to_owned())),
                    SettingListSource::Microphones => {
                        SettingValue::ListItem(Some("usb-mic".to_owned()))
                    }
                    SettingListSource::SpeechModels => {
                        SettingValue::ListItem(Some("nano".to_owned()))
                    }
                    SettingListSource::Languages => SettingValue::ListItem(Some("es".to_owned())),
                    SettingListSource::Services => {
                        let openai = crate::provider::find_provider_preset("openai").unwrap();
                        edited.providers.push(openai.to_config(None, None));
                        SettingValue::ListItem(Some("openai".to_owned()))
                    }
                },
            };

            set_setting(&mut edited, desc.id, alternate.clone())
                .unwrap_or_else(|err| panic!("set_setting({}) failed: {err}", desc.id));
            assert_eq!(
                get_setting(&edited, desc.id).unwrap(),
                alternate,
                "round-trip failed for {}",
                desc.id
            );
        }
    }

    #[test]
    fn set_setting_rejects_unknown_ids_wrong_types_and_out_of_range_values() {
        let mut settings = Settings::default();
        assert!(get_setting(&settings, "does_not_exist").is_err());
        assert!(set_setting(&mut settings, "does_not_exist", SettingValue::Bool(true)).is_err());
        assert!(set_setting(&mut settings, "sounds", SettingValue::Number(Some(1))).is_err());
        assert!(
            set_setting(
                &mut settings,
                "updates.channel",
                SettingValue::Choice("beta".to_owned())
            )
            .is_err()
        );
        assert!(
            set_setting(
                &mut settings,
                "history.retention_days",
                SettingValue::Number(Some(99_999))
            )
            .is_err()
        );
        assert!(
            set_setting(
                &mut settings,
                "mode",
                SettingValue::ListItem(Some("no-such-mode".to_owned()))
            )
            .is_err()
        );
        assert!(set_setting(&mut settings, "mode", SettingValue::ListItem(None)).is_err());
        // The words go there, so it has to be connected, and not the model on this computer.
        for id in ["openai", "local"] {
            let service = SettingValue::ListItem(Some(id.to_owned()));
            assert!(set_setting(&mut settings, "fix_slips", service).is_err());
        }
        assert!(
            set_setting(
                &mut settings,
                "spoken_language",
                SettingValue::ListItem(Some("klingon".to_owned()))
            )
            .is_err()
        );
    }

    #[test]
    fn neither_shortcut_can_be_set_to_the_keys_of_the_other() {
        let mut settings = Settings::default();
        let keys = |keys: &str| SettingValue::Shortcut(HotkeyBinding::parse(keys).unwrap());
        let paste = SettingValue::Shortcut(settings.paste_last.shortcut.clone());
        // Off, it takes no keys away.
        set_setting(&mut settings, "hotkey", paste.clone()).unwrap();
        let before = settings.clone();
        assert!(
            set_setting(
                &mut settings,
                "paste_last.enabled",
                SettingValue::Bool(true)
            )
            .is_err()
        );
        assert_eq!(settings, before);
        set_setting(&mut settings, "hotkey", keys("F9")).unwrap();
        set_setting(
            &mut settings,
            "paste_last.enabled",
            SettingValue::Bool(true),
        )
        .unwrap();
        assert!(set_setting(&mut settings, "hotkey", paste).is_err());
        assert!(set_setting(&mut settings, "paste_last.shortcut", keys("F9")).is_err());
        assert!(set_setting(&mut settings, "paste_last.shortcut", keys("Left Option")).is_err());
        set_setting(&mut settings, "paste_last.shortcut", keys("F10")).unwrap();
        assert_eq!(settings.paste_last_shortcut().unwrap().to_string(), "F10");
        // The same goes for the one that talks to Onset.
        let on = SettingValue::Bool(true);
        set_setting(&mut settings, "helper.talk_shortcut", keys("F9")).unwrap();
        // Turning it on takes other keys than those of another shortcut.
        set_setting(&mut settings, "helper.talk", on).unwrap();
        assert!(set_setting(&mut settings, "helper.talk_shortcut", keys("F10")).is_err());
        assert!(set_setting(&mut settings, "hotkey", keys("Right Command+D")).is_err());
        assert_eq!(
            settings.talk_shortcut().unwrap().to_string(),
            "Right Command"
        );
    }

    #[test]
    fn questions_go_only_to_a_connected_service() {
        let mut settings = Settings::default();
        let to = |id: &str| SettingValue::ListItem(Some(id.to_owned()));
        assert!(set_setting(&mut settings, "helper.answers", to("local")).is_err());
        assert!(set_setting(&mut settings, "helper.answers", to("gone")).is_err());
        assert_eq!(settings.helper.answers, None);
    }

    /// What the iPhone app may offer of the desktop's settings. The rest would do nothing there: no
    /// shortcut, no paste, no sign-in, no updates of its own, and the speech model is Apple's.
    #[test]
    fn the_iphone_gets_only_the_settings_that_do_something_there() {
        let on_ios: Vec<_> = setting_descriptors()
            .into_iter()
            .filter(|desc| desc.platforms.contains(&SettingPlatform::Ios))
            .map(|desc| desc.id)
            .collect();
        assert_eq!(
            on_ios,
            [
                "smart_formatting",
                "learn_from_edits",
                "own_voice",
                "mode",
                "history.enabled",
                "history.retention_days"
            ]
        );
        for desc in setting_descriptors() {
            assert!(
                desc.platforms.contains(&SettingPlatform::MacOs),
                "{} left the Mac",
                desc.id
            );
        }
    }

    #[test]
    fn help_names_the_device_it_is_read_on() {
        for desc in setting_descriptors() {
            assert_eq!(desc.help_on(SettingPlatform::MacOs), desc.help);
            if desc.platforms.contains(&SettingPlatform::Windows) {
                let help = desc.help_on(SettingPlatform::Windows);
                assert!(!help.contains("Mac"), "{}: {help}", desc.id);
            }
            if desc.platforms.contains(&SettingPlatform::Ios) {
                let help = desc.help_on(SettingPlatform::Ios);
                for wrong in ["Mac", "PC", "shortcut", "app style"] {
                    assert!(!help.contains(wrong), "{}: {help}", desc.id);
                }
            }
        }
        let history = setting_descriptor("history.enabled").unwrap();
        assert_eq!(history.help, "Your history is stored on this Mac.");
        assert_eq!(
            history.help_on(SettingPlatform::Ios),
            "Your history is stored on this iPhone."
        );
    }

    #[test]
    fn iphone_only_settings_have_words_and_ids_of_their_own() {
        let mut ids: BTreeSet<_> = setting_descriptors().iter().map(|desc| desc.id).collect();
        for setting in IOS_SETTINGS {
            assert!(ids.insert(setting.id), "{} is used twice", setting.id);
            assert!(!setting.label.is_empty() && !setting.help.is_empty());
        }
    }

    #[test]
    fn runtime_settings_modes_and_style_groups_are_all_listed_in_parity_toml() {
        let parity = include_str!("../../../docs/parity.toml");
        let described = setting_descriptors();
        for id in described
            .iter()
            .map(|desc| desc.id)
            .chain(IOS_SETTINGS.iter().map(|setting| setting.id))
        {
            assert!(
                parity.contains(&format!("\"{id}\"")),
                "described setting {id} missing from docs/parity.toml"
            );
        }
        for mode in crate::mode::Mode::built_in()
            .into_iter()
            .chain([crate::mode::Mode::raw()])
        {
            let needle = format!("\"{}\"", mode.id.as_str());
            assert!(
                parity.contains(&needle),
                "built-in mode {} missing from docs/parity.toml",
                mode.id.as_str()
            );
        }
        for rule in crate::style::AppStyles::default().rules() {
            let needle = format!("\"{}\"", rule.id);
            assert!(
                parity.contains(&needle),
                "built-in app style group {} missing from docs/parity.toml",
                rule.id
            );
        }
    }
}
