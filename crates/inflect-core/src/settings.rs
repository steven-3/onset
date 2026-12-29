use crate::build_info::{BuildInfo, UpdateChannel};
use crate::copy;
use crate::ids::{ModeId, ModelId, ProviderId};
use crate::mode::{Mode, PolishBackend};
use crate::provider::{CHATGPT_ID, ProviderConfig, ProviderKind};
use crate::style::AppStyles;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Modifier {
    Control,
    LeftControl,
    RightControl,
    Option,
    LeftOption,
    RightOption,
    Shift,
    LeftShift,
    RightShift,
    Command,
    LeftCommand,
    RightCommand,
    Fn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModifierFamily {
    Control,
    Option,
    Shift,
    Command,
    Fn,
}

impl Modifier {
    fn family(self) -> ModifierFamily {
        match self {
            Self::Control | Self::LeftControl | Self::RightControl => ModifierFamily::Control,
            Self::Option | Self::LeftOption | Self::RightOption => ModifierFamily::Option,
            Self::Shift | Self::LeftShift | Self::RightShift => ModifierFamily::Shift,
            Self::Command | Self::LeftCommand | Self::RightCommand => ModifierFamily::Command,
            Self::Fn => ModifierFamily::Fn,
        }
    }

    fn sort_order(self) -> u8 {
        match self.family() {
            ModifierFamily::Control => 0,
            ModifierFamily::Option => 1,
            ModifierFamily::Shift => 2,
            ModifierFamily::Command => 3,
            ModifierFamily::Fn => 4,
        }
    }

    pub fn is_side_specific(self) -> bool {
        matches!(
            self,
            Self::LeftControl
                | Self::RightControl
                | Self::LeftOption
                | Self::RightOption
                | Self::LeftShift
                | Self::RightShift
                | Self::LeftCommand
                | Self::RightCommand
        )
    }

    /// Whether one key press can be both: the same modifier, on the same side or on any.
    fn overlaps(self, other: Self) -> bool {
        self.family() == other.family()
            && (self == other || !self.is_side_specific() || !other.is_side_specific())
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Control => "⌃",
            Self::LeftControl => "Left ⌃",
            Self::RightControl => "Right ⌃",
            Self::Option => "⌥",
            Self::LeftOption => "Left ⌥",
            Self::RightOption => "Right ⌥",
            Self::Shift => "⇧",
            Self::LeftShift => "Left ⇧",
            Self::RightShift => "Right ⇧",
            Self::Command => "⌘",
            Self::LeftCommand => "Left ⌘",
            Self::RightCommand => "Right ⌘",
            Self::Fn => "Fn",
        }
    }

    pub fn parse(input: &str) -> std::result::Result<Self, HotkeyParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(HotkeyParseError::EmptyToken);
        }
        let normalized = normalize_token(trimmed);
        match normalized.as_str() {
            "ctrl" | "control" | "⌃" => Ok(Self::Control),
            "lctrl" | "leftctrl" | "leftcontrol" => Ok(Self::LeftControl),
            "rctrl" | "rightctrl" | "rightcontrol" => Ok(Self::RightControl),
            "opt" | "option" | "alt" | "⌥" => Ok(Self::Option),
            "lopt" | "lalt" | "leftopt" | "leftoption" | "leftalt" => Ok(Self::LeftOption),
            "ropt" | "ralt" | "rightopt" | "rightoption" | "rightalt" => Ok(Self::RightOption),
            "shift" | "⇧" => Ok(Self::Shift),
            "lshift" | "leftshift" => Ok(Self::LeftShift),
            "rshift" | "rightshift" => Ok(Self::RightShift),
            "cmd" | "command" | "meta" | "super" | "⌘" => Ok(Self::Command),
            "lcmd" | "leftcmd" | "leftcommand" => Ok(Self::LeftCommand),
            "rcmd" | "rightcmd" | "rightcommand" => Ok(Self::RightCommand),
            "fn" | "globe" | "function" | "🌐" => Ok(Self::Fn),
            _ => Err(HotkeyParseError::UnknownToken(trimmed.to_owned())),
        }
    }
}

impl fmt::Display for Modifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Control => "Control",
            Self::LeftControl => "Left Control",
            Self::RightControl => "Right Control",
            Self::Option => "Option",
            Self::LeftOption => "Left Option",
            Self::RightOption => "Right Option",
            Self::Shift => "Shift",
            Self::LeftShift => "Left Shift",
            Self::RightShift => "Right Shift",
            Self::Command => "Command",
            Self::LeftCommand => "Left Command",
            Self::RightCommand => "Right Command",
            Self::Fn => "Fn",
        };
        f.write_str(label)
    }
}

fn normalize_token(raw: &str) -> String {
    raw.chars()
        .filter(|ch| !ch.is_whitespace() && *ch != '-' && *ch != '_')
        .flat_map(char::to_lowercase)
        .collect()
}

fn canonicalize_key(raw: &str) -> std::result::Result<(String, bool), HotkeyParseError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(HotkeyParseError::EmptyToken);
    }
    let normalized = normalize_token(trimmed);
    match normalized.as_str() {
        "esc" | "escape" | "capslock" | "caps" => {
            return Err(HotkeyParseError::ReservedKey(trimmed.to_owned()));
        }
        _ => {}
    }

    if let Some(num_str) = normalized.strip_prefix('f')
        && !num_str.is_empty()
        && num_str.bytes().all(|b| b.is_ascii_digit())
        && let Ok(n) = num_str.parse::<u8>()
        && (1..=20).contains(&n)
    {
        return Ok((format!("F{n}"), true));
    }

    if trimmed.len() == 1 {
        let ch = trimmed.chars().next().unwrap();
        if ch.is_ascii_alphabetic() {
            return Ok((ch.to_ascii_uppercase().to_string(), false));
        }
        if ch.is_ascii_digit() {
            return Ok((ch.to_string(), false));
        }
    }

    let named = match normalized.as_str() {
        "space" | "spacebar" => "Space",
        "return" | "enter" => "Return",
        "tab" => "Tab",
        "delete" | "backspace" => "Delete",
        "forwarddelete" | "del" => "ForwardDelete",
        "left" | "leftarrow" => "Left",
        "right" | "rightarrow" => "Right",
        "up" | "uparrow" => "Up",
        "down" | "downarrow" => "Down",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" => "PageDown",
        "minus" => "Minus",
        "equal" | "equals" | "=" => "Equal",
        "leftbracket" | "[" => "LeftBracket",
        "rightbracket" | "]" => "RightBracket",
        "backslash" | "\\" => "Backslash",
        "semicolon" | ";" => "Semicolon",
        "quote" | "apostrophe" | "'" => "Quote",
        "comma" | "," => "Comma",
        "period" | "dot" | "." => "Period",
        "slash" | "/" => "Slash",
        "grave" | "backtick" | "`" => "Grave",
        _ => {
            if trimmed == "-" {
                "Minus"
            } else {
                return Err(HotkeyParseError::UnknownToken(trimmed.to_owned()));
            }
        }
    };
    Ok((named.to_owned(), false))
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum HotkeyParseError {
    #[error("hotkey binding cannot be empty")]
    Empty,
    #[error("empty token in hotkey binding")]
    EmptyToken,
    #[error("unknown key or modifier: {0}")]
    UnknownToken(String),
    #[error("duplicate or conflicting modifier: {0}")]
    DuplicateModifier(Modifier),
    #[error("multiple non-modifier keys in one binding: {0}")]
    MultipleKeys(String),
    #[error("key '{0}' cannot be used in a global hotkey")]
    ReservedKey(String),
    #[error("modifier-only hotkey must use a single modifier")]
    MultipleStandaloneModifiers,
    #[error("key '{0}' requires at least one non-shift modifier")]
    MissingModifier(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyBinding {
    pub modifiers: Vec<Modifier>,
    pub key: Option<String>,
}

impl HotkeyBinding {
    pub fn right_option() -> Self {
        Self::modifier_only(Modifier::RightOption)
    }

    pub fn right_control() -> Self {
        Self::modifier_only(Modifier::RightControl)
    }

    pub fn fn_key() -> Self {
        Self::modifier_only(Modifier::Fn)
    }

    pub fn modifier_only(modifier: Modifier) -> Self {
        Self {
            modifiers: vec![modifier],
            key: None,
        }
    }

    pub fn is_modifier_only(&self) -> bool {
        self.key.is_none() && self.modifiers.len() == 1
    }

    pub fn validate(&self) -> std::result::Result<(), HotkeyParseError> {
        if self.modifiers.is_empty() && self.key.is_none() {
            return Err(HotkeyParseError::Empty);
        }

        let mut seen_families = Vec::with_capacity(self.modifiers.len());
        for &modifier in &self.modifiers {
            let family = modifier.family();
            if seen_families.contains(&family) {
                return Err(HotkeyParseError::DuplicateModifier(modifier));
            }
            seen_families.push(family);
        }

        match &self.key {
            None => {
                if self.modifiers.len() != 1 {
                    return Err(HotkeyParseError::MultipleStandaloneModifiers);
                }
                Ok(())
            }
            Some(raw_key) => {
                let (canonical, is_function_key) = canonicalize_key(raw_key)?;
                let has_non_shift = self
                    .modifiers
                    .iter()
                    .any(|modifier| modifier.family() != ModifierFamily::Shift);
                if !is_function_key && !has_non_shift {
                    return Err(HotkeyParseError::MissingModifier(canonical));
                }
                Ok(())
            }
        }
    }

    pub fn parse(input: &str) -> std::result::Result<Self, HotkeyParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(HotkeyParseError::Empty);
        }

        let mut modifiers = Vec::new();
        let mut seen_families = Vec::new();
        let mut key: Option<String> = None;

        for part in trimmed.split('+') {
            let token = part.trim();
            if token.is_empty() {
                return Err(HotkeyParseError::EmptyToken);
            }
            if let Ok(modifier) = Modifier::parse(token) {
                let family = modifier.family();
                if seen_families.contains(&family) {
                    return Err(HotkeyParseError::DuplicateModifier(modifier));
                }
                seen_families.push(family);
                modifiers.push(modifier);
                continue;
            }
            let (canonical_key, _) = canonicalize_key(token)?;
            if key.is_some() {
                return Err(HotkeyParseError::MultipleKeys(canonical_key));
            }
            key = Some(canonical_key);
        }

        modifiers.sort_by_key(|modifier| modifier.sort_order());
        let binding = Self { modifiers, key };
        binding.validate()?;
        Ok(binding)
    }

    /// Whether somebody who presses the keys of `other` presses these too. `self` may be a single
    /// modifier, which counts when `other` cannot be pressed without it.
    fn is_pressed_with(&self, other: &Self) -> bool {
        let Some(key) = &self.key else {
            // A shortcut that takes the modifier on either side can be pressed with the other one.
            return self.modifiers.iter().all(|mine| {
                let mut theirs = other.modifiers.iter();
                theirs.any(|theirs| {
                    mine.overlaps(*theirs) && (!mine.is_side_specific() || mine == theirs)
                })
            });
        };
        // The listener lets Fn be held beside a shortcut that does not name it.
        let without_fn = |binding: &Self| -> Vec<Modifier> {
            let all = binding.modifiers.iter().copied();
            all.filter(|m| *m != Modifier::Fn).collect()
        };
        let (mine, theirs) = (without_fn(self), without_fn(other));
        let same_key = other
            .key
            .as_deref()
            .is_some_and(|other| canonicalize_key(other).ok() == canonicalize_key(key).ok());
        same_key
            && mine.len() == theirs.len()
            && mine.iter().all(|m| theirs.iter().any(|t| m.overlaps(*t)))
    }

    pub fn display_symbols(&self) -> String {
        if self.key.is_none() && self.modifiers.len() == 1 {
            return self.modifiers[0].symbol().to_owned();
        }
        let mut out = String::new();
        for (idx, modifier) in self.modifiers.iter().enumerate() {
            let sym = modifier.symbol();
            if idx > 0
                && !out.ends_with(' ')
                && (modifier.is_side_specific() || matches!(modifier, Modifier::Fn))
            {
                out.push(' ');
            }
            out.push_str(sym);
            if modifier.is_side_specific() || matches!(modifier, Modifier::Fn) {
                out.push(' ');
            }
        }
        if let Some(key) = &self.key {
            out.push_str(key);
        }
        out
    }
}

impl FromStr for HotkeyBinding {
    type Err = HotkeyParseError;

    fn from_str(s: &str) -> std::result::Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl fmt::Display for HotkeyBinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (idx, modifier) in self.modifiers.iter().enumerate() {
            if idx > 0 {
                f.write_str("+")?;
            }
            write!(f, "{modifier}")?;
        }
        if let Some(key) = &self.key {
            if !self.modifiers.is_empty() {
                f.write_str("+")?;
            }
            f.write_str(key)?;
        }
        Ok(())
    }
}

impl Default for HotkeyBinding {
    fn default() -> Self {
        #[cfg(target_os = "windows")]
        {
            Self::right_control()
        }
        #[cfg(not(target_os = "windows"))]
        {
            Self::right_option()
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Activation {
    Hold,
    Toggle,
    #[default]
    HoldAndDoubleTap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteBehavior {
    pub paste_at_cursor: bool,
    pub restore_clipboard: bool,
}

impl Default for PasteBehavior {
    fn default() -> Self {
        Self {
            paste_at_cursor: true,
            restore_clipboard: true,
        }
    }
}

/// The shortcut that pastes the last dictation once more.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteLast {
    pub enabled: bool,
    pub shortcut: HotkeyBinding,
}

impl Default for PasteLast {
    /// Control+Command+V, and Win+Alt+V on Windows. There Ctrl+Alt is AltGr, Ctrl+V, Alt+V and
    /// Ctrl+Shift+V paste in terminals and in Claude Code, Right Ctrl is hold to talk, and Win+V
    /// and Win+Ctrl+V belong to Windows.
    fn default() -> Self {
        let beside_command = if cfg!(target_os = "windows") {
            Modifier::Option
        } else {
            Modifier::Control
        };
        Self {
            enabled: false,
            shortcut: HotkeyBinding {
                modifiers: vec![beside_command, Modifier::Command],
                key: Some("V".to_owned()),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WarmPolicy {
    /// Seconds without a dictation after which the models leave memory. `None` keeps them.
    /// [`WarmPolicy::AUTOMATIC`] lets the computer's memory decide.
    pub unload_after_idle_secs: Option<u32>,
    /// Audio kept from before the key press. Above zero the microphone stays open between
    /// dictations while the speech model is loaded, and the system shows it as in use.
    pub preroll_ms: u32,
}

impl WarmPolicy {
    /// A number, and not a word, so that an older version still reads the settings file. It
    /// then keeps the models loaded.
    pub const AUTOMATIC: u32 = u32::MAX;
    /// What automatic means where memory is short or its size is not known, and what every
    /// version before it did.
    pub const IDLE_SECS: u32 = 300;
}

impl Default for WarmPolicy {
    fn default() -> Self {
        Self {
            unload_after_idle_secs: Some(Self::AUTOMATIC),
            preroll_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryPolicy {
    pub enabled: bool,
    pub max_entries: Option<u32>,
    pub retention_days: Option<u32>,
}

impl Default for HistoryPolicy {
    fn default() -> Self {
        Self {
            enabled: true,
            max_entries: None,
            retention_days: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    pub channel: UpdateChannel,
    pub auto_check: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            channel: BuildInfo::current().default_update_channel(),
            auto_check: true,
        }
    }
}

/// What the helper tells (docs/HELPER.md): the threads of T3 Code, which need a connected machine,
/// and what is coming up in the calendar and the reminders, which are off until the user turns them on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HelperSettings {
    pub waiting: bool,
    pub finished: bool,
    pub failed: bool,
    /// The connected machines. Their sign-ins are in the Keychain and not here.
    pub servers: Vec<HelperServer>,
    /// Reads the calendar of this computer. The three after it are what it tells.
    pub calendar: bool,
    pub events: bool,
    pub flights: bool,
    pub evening: bool,
    /// Reads the reminders of this computer. The two after it are what it tells.
    pub reminders: bool,
    pub due: bool,
    pub today: bool,
    /// Shows the whole day once in the morning. It then stands for `today` too.
    pub brief: bool,
    /// The user holds `talk_shortcut` and tells Onset something, which is never typed.
    pub talk: bool,
    pub talk_shortcut: HotkeyBinding,
    /// The connected service that answers what is no command. `None` until the user picks one,
    /// which is their consent that the words of a question go there.
    pub answers: Option<ProviderId>,
    /// The last messages of the threads the user asks about may go to the service in `answers`.
    pub read_threads: bool,
    /// The user may write to a thread, with a sign-in of its own that T3 Code gives for it.
    pub write_threads: bool,
    /// A question about what the user sees may take the text of the window in front to the service in `answers`.
    pub read_window: bool,
    /// What is said to Buddy and what he answers goes into a file on this Mac.
    pub keep_talks: bool,
    /// Other apps on this Mac may use Buddy as a server with tools: tell the user something, ask
    /// them, add a reminder.
    pub serves: bool,
    /// The same apps may read what is in the calendar and the reminders.
    pub serves_day: bool,
    /// The id of the search that the user connected, such as `parallel`. Its key is in the Keychain
    /// and not here.
    pub web_search: Option<String>,
    /// The servers with tools that the user connected. Only Buddy on the Mac uses any.
    pub tools: Vec<HelperTool>,
    /// The place that the user named last when they asked for the weather, for a question without one.
    pub weather_place: Option<String>,
    /// What was told in the last days, so that a new start does not tell it again.
    pub told: Vec<HelperTold>,
    /// The timers that run, so that they outlive a new start. Only Buddy on the Mac sets any.
    pub timers: Vec<HelperTimer>,
}

impl Default for HelperSettings {
    fn default() -> Self {
        Self {
            waiting: true,
            finished: true,
            failed: true,
            servers: Vec::new(),
            calendar: false,
            events: true,
            flights: true,
            evening: true,
            reminders: false,
            due: true,
            today: true,
            brief: false,
            talk: false,
            talk_shortcut: talk_shortcut(),
            answers: None,
            read_threads: false,
            write_threads: false,
            read_window: false,
            keep_talks: false,
            serves: false,
            serves_day: false,
            web_search: None,
            tools: Vec::new(),
            weather_place: None,
            told: Vec::new(),
            timers: Vec::new(),
        }
    }
}

/// Right Command is beside Right Option on every Mac keyboard, and macOS does nothing when it is
/// held alone. Right Control is missing on a MacBook. On Windows the talk shortcut does not work yet.
fn talk_shortcut() -> HotkeyBinding {
    HotkeyBinding::modifier_only(Modifier::RightCommand)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperServer {
    /// Its address without a path.
    pub server: String,
    pub name: String,
}

/// A server with tools that Buddy may use. Its key is in the Keychain and not here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperTool {
    /// Made from the name, such as `google-flights`.
    pub id: String,
    pub name: String,
    /// An https address, or the command that starts a program on this computer.
    pub reach: String,
    /// The field of a request that holds the key, or the variable for a program. `None`: a bearer
    /// token.
    pub key_name: Option<String>,
    pub is_on: bool,
    /// The names of those that Buddy may use. What the server adds later is not among them.
    pub allowed: Vec<String>,
}

/// Something from the calendar or the reminders that was told, without saying what: `key` is only a
/// number made from its id and time. Times are in milliseconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperTold {
    pub key: u64,
    pub at: u64,
    /// The user chose Later.
    pub again: Option<u64>,
    /// It was Onset's own idea, of which there are only a few a day.
    pub own: bool,
}

/// A timer that the user asked for. It is gone from here when it is over and the user has seen it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HelperTimer {
    pub id: u64,
    /// In the words of the user, or empty.
    pub name: String,
    /// In milliseconds since 1970.
    pub ends: u64,
    pub length_ms: u64,
}

pub const DEFAULT_LLM_TIMEOUT_MS: u32 = 2_500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: HotkeyBinding,
    pub activation: Activation,
    pub mic_device: Option<String>,
    pub speech_model: Option<ModelId>,
    /// The language the user speaks: a code such as `en`, or [`crate::ANY_LANGUAGE`]. `None` is
    /// this computer's first language, or English when the speech model does not know it. A
    /// file written before this existed loads with `None`.
    pub spoken_language: Option<String>,
    /// The mode picked for every app, or on Auto the mode of the apps no rule names. Read it with
    /// `picked` and change it with `pick` (`pick.rs`).
    pub mode: ModeId,
    /// While one mode is picked for every app: the mode Auto had for the apps no rule names, so
    /// that Auto comes back as it was. A file written before Auto existed has none.
    pub mode_for_other_apps: Option<ModeId>,
    pub modes: Vec<Mode>,
    pub providers: Vec<ProviderConfig>,
    pub paste: PasteBehavior,
    pub paste_last: PasteLast,
    pub warm: WarmPolicy,
    pub history: HistoryPolicy,
    pub llm_timeout_ms: u32,
    pub sounds: bool,
    pub launch_at_login: bool,
    /// The user corrects a name in the text field, and Onset writes it that way from then on.
    /// Files written before it worked have a `learn_from_corrections` that did nothing and was
    /// always false. It has another name so that they load with it on.
    pub learn_from_edits: bool,
    /// Writes spoken lists, numbers, formatting commands and spelled-out words the way the
    /// speaker meant them. Every mode but Raw, which the list no longer shows. On by default, and
    /// a file from before settings version 7, when it was off by default, loads with it on.
    pub smart_formatting: bool,
    /// The names in the window in front help with a dictation into it. What is read lives in
    /// memory for that dictation and goes nowhere. On unless the user turns it off.
    pub read_screen: bool,
    /// The app a dictation goes to picks its style: the mode Auto. A file written before this
    /// existed loads with the built-in rules enabled. An explicit opt-out stays off.
    pub app_styles: AppStyles,
    /// Words in the recording bar keep up while the user talks: the speech helper decodes
    /// short previews between pauses. On unless the user turns it off: words that wait for a
    /// pause look as if Onset had stopped listening. Off, the bar gets its words at pauses, and
    /// a release in the middle of a sentence never waits for a preview's last few milliseconds.
    pub live_words: bool,
    /// The connected service that reads a dictation after release, when a slip may be announced in
    /// it, and applies the slip ("no wait, I meant Wednesday"). `None` until the user picks one,
    /// which is their consent that the words go there, also where an app picked the style.
    pub fix_slips: Option<ProviderId>,
    /// Dictations leave out what other people in the room and a television say. Off until the user
    /// turns it on, because it needs a download ([`crate::SPEAKER_MODEL`]).
    pub own_voice: bool,
    /// Release channel and background update check switch. Defaults to the channel the
    /// installed build came from and `auto_check` on.
    pub updates: UpdateSettings,
    pub helper: HelperSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: HotkeyBinding::default(),
            activation: Activation::default(),
            mic_device: None,
            speech_model: None,
            spoken_language: None,
            mode: ModeId::clean(),
            mode_for_other_apps: None,
            modes: Mode::built_in(),
            providers: Vec::new(),
            paste: PasteBehavior::default(),
            paste_last: PasteLast::default(),
            warm: WarmPolicy::default(),
            history: HistoryPolicy::default(),
            llm_timeout_ms: DEFAULT_LLM_TIMEOUT_MS,
            sounds: true,
            launch_at_login: false,
            learn_from_edits: true,
            smart_formatting: true,
            read_screen: true,
            app_styles: AppStyles::default(),
            live_words: true,
            fix_slips: None,
            own_voice: false,
            updates: UpdateSettings::default(),
            helper: HelperSettings::default(),
        }
    }
}

impl Settings {
    /// The shortcut that pastes the last dictation, while it is on. One that clashes with hold to
    /// talk, as a file changed by hand can have, does nothing: hold to talk goes first.
    pub fn paste_last_shortcut(&self) -> Option<&HotkeyBinding> {
        let works = self.paste_last.enabled && self.check_paste_last().is_ok();
        works.then_some(&self.paste_last.shortcut)
    }

    /// What is wrong with the shortcut that pastes the last dictation, in words for the user. It
    /// may not be, or need, the keys of hold to talk while it is on.
    pub fn check_paste_last(&self) -> std::result::Result<(), &'static str> {
        let shortcut = &self.paste_last.shortcut;
        if shortcut.key.is_none() {
            return Err(copy::PASTE_LAST_NEEDS_KEY);
        }
        if self.paste_last.enabled && self.hotkey.is_pressed_with(shortcut) {
            return Err(copy::PASTE_LAST_SAME_KEYS);
        }
        Ok(())
    }

    /// The shortcut that talks to Onset, while it is on. One that clashes with another, as a file
    /// changed by hand can have, does nothing.
    pub fn talk_shortcut(&self) -> Option<&HotkeyBinding> {
        let works = self.helper.talk && self.check_talk().is_ok();
        works.then_some(&self.helper.talk_shortcut)
    }

    /// What is wrong with the shortcut that talks to Onset, in words for the user.
    pub fn check_talk(&self) -> std::result::Result<(), &'static str> {
        let talk = &self.helper.talk_shortcut;
        let clashes =
            |other: &HotkeyBinding| talk.is_pressed_with(other) || other.is_pressed_with(talk);
        if !self.helper.talk {
            return Ok(());
        }
        if clashes(&self.hotkey) {
            return Err(copy::TALK_SAME_AS_HOLD);
        }
        if self.paste_last.enabled && clashes(&self.paste_last.shortcut) {
            return Err(copy::TALK_SAME_AS_PASTE_LAST);
        }
        Ok(())
    }

    /// Gives the shortcut that talks to Onset other keys when another shortcut has its own, so that
    /// turning it on just works.
    pub fn free_talk_shortcut(&mut self) {
        const OTHERS: [Modifier; 3] = [
            Modifier::RightCommand,
            Modifier::RightOption,
            Modifier::RightControl,
        ];
        let first = self.helper.talk_shortcut.clone();
        for other in OTHERS {
            if self.check_talk().is_ok() {
                return;
            }
            self.helper.talk_shortcut = HotkeyBinding::modifier_only(other);
        }
        if self.check_talk().is_err() {
            self.helper.talk_shortcut = first;
        }
    }

    /// What is wrong with the shortcuts together, in words for the user.
    pub fn check_shortcuts(&self) -> std::result::Result<(), &'static str> {
        self.check_paste_last()?;
        self.check_talk()
    }

    /// Whether `id` is a connected service, and not the model on this computer.
    pub fn is_a_service(&self, id: &ProviderId) -> bool {
        self.providers.iter().any(|provider| {
            &provider.id == id && !matches!(provider.kind, ProviderKind::LocalLlama { .. })
        })
    }

    /// The connected service to suggest for answering questions: a ChatGPT plan, which costs nothing
    /// extra, else the one that fixes slips, else the first that writes a mode, else the first.
    pub fn suggested_answers(&self) -> Option<&ProviderId> {
        let services = || {
            self.providers
                .iter()
                .map(|provider| &provider.id)
                .filter(|id| self.is_a_service(id))
        };
        let writes = |id: &&ProviderId| {
            self.modes
                .iter()
                .any(|mode| matches!(&mode.polish, PolishBackend::Llm(by) if by == *id))
        };
        services()
            .find(|id| id.0 == CHATGPT_ID)
            .or_else(|| services().find(|id| self.fix_slips.as_ref() == Some(id)))
            .or_else(|| services().find(writes))
            .or_else(|| services().next())
    }

    /// The mode with this id: one from the list, else a built-in one the list does not show.
    pub fn find_mode(&self, id: &ModeId) -> Option<Mode> {
        self.modes
            .iter()
            .find(|mode| &mode.id == id)
            .cloned()
            .or_else(|| Mode::built_in_by_id(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ids::SecretRef;

    #[test]
    fn parses_single_modifiers_including_left_right_and_aliases() {
        let cases = [
            ("Right Option", Modifier::RightOption),
            ("ropt", Modifier::RightOption),
            ("right-alt", Modifier::RightOption),
            ("Left Option", Modifier::LeftOption),
            ("Right Command", Modifier::RightCommand),
            ("rcmd", Modifier::RightCommand),
            ("Right Control", Modifier::RightControl),
            ("rctrl", Modifier::RightControl),
            ("Left Control", Modifier::LeftControl),
            ("Left Shift", Modifier::LeftShift),
            ("Right Shift", Modifier::RightShift),
            ("Fn", Modifier::Fn),
            ("Globe", Modifier::Fn),
            ("globe", Modifier::Fn),
        ];

        for (input, expected_mod) in cases {
            let parsed = HotkeyBinding::parse(input)
                .unwrap_or_else(|err| panic!("failed to parse '{input}': {err}"));
            assert_eq!(parsed, HotkeyBinding::modifier_only(expected_mod));
            assert!(parsed.is_modifier_only());
        }
    }

    #[test]
    fn parses_combinations_and_normalizes_order_and_case() {
        let parsed = HotkeyBinding::parse("  opt + CTRL + space ").unwrap();
        assert_eq!(
            parsed,
            HotkeyBinding {
                modifiers: vec![Modifier::Control, Modifier::Option],
                key: Some("Space".to_owned()),
            }
        );
        assert!(!parsed.is_modifier_only());

        let cmd_shift_k = HotkeyBinding::parse("shift+cmd+k").unwrap();
        assert_eq!(
            cmd_shift_k,
            HotkeyBinding {
                modifiers: vec![Modifier::Shift, Modifier::Command],
                key: Some("K".to_owned()),
            }
        );

        let side_combo = HotkeyBinding::parse("Right Option + Return").unwrap();
        assert_eq!(
            side_combo,
            HotkeyBinding {
                modifiers: vec![Modifier::RightOption],
                key: Some("Return".to_owned()),
            }
        );

        let bare_fn_key = HotkeyBinding::parse("f12").unwrap();
        assert_eq!(
            bare_fn_key,
            HotkeyBinding {
                modifiers: Vec::new(),
                key: Some("F12".to_owned()),
            }
        );
    }

    #[test]
    fn display_round_trips_through_parse() {
        let bindings = [
            HotkeyBinding::right_option(),
            HotkeyBinding::fn_key(),
            HotkeyBinding::modifier_only(Modifier::RightCommand),
            HotkeyBinding::modifier_only(Modifier::RightControl),
            HotkeyBinding::default(),
            HotkeyBinding {
                modifiers: vec![Modifier::LeftControl, Modifier::Shift, Modifier::Command],
                key: Some("D".to_owned()),
            },
            HotkeyBinding {
                modifiers: Vec::new(),
                key: Some("F18".to_owned()),
            },
        ];

        for binding in bindings {
            let rendered = binding.to_string();
            let reparsed: HotkeyBinding = rendered
                .parse()
                .unwrap_or_else(|err| panic!("failed to reparse '{rendered}': {err}"));
            assert_eq!(reparsed, binding);
        }

        let combo = HotkeyBinding {
            modifiers: vec![Modifier::Control, Modifier::Option],
            key: Some("Space".to_owned()),
        };
        assert_eq!(HotkeyBinding::right_option().to_string(), "Right Option");
        assert_eq!(HotkeyBinding::right_control().to_string(), "Right Control");
        #[cfg(target_os = "windows")]
        {
            assert_eq!(HotkeyBinding::default(), HotkeyBinding::right_control());
            assert_eq!(HotkeyBinding::default().to_string(), "Right Control");
            assert_eq!(HotkeyBinding::default().display_symbols(), "Right ⌃");
        }
        #[cfg(not(target_os = "windows"))]
        {
            assert_eq!(HotkeyBinding::default(), HotkeyBinding::right_option());
            assert_eq!(HotkeyBinding::default().to_string(), "Right Option");
            assert_eq!(HotkeyBinding::default().display_symbols(), "Right ⌥");
        }
        assert_eq!(combo.to_string(), "Control+Option+Space");
        assert_eq!(HotkeyBinding::fn_key().to_string(), "Fn");
        assert_eq!(HotkeyBinding::right_option().display_symbols(), "Right ⌥");
        assert_eq!(combo.display_symbols(), "⌃⌥Space");
        let both_sides = HotkeyBinding::parse("RightCtrl+RightAlt+Space").expect("parse");
        assert_eq!(both_sides.display_symbols(), "Right ⌃ Right ⌥ Space");
    }

    #[test]
    fn the_paste_shortcut_may_not_be_or_need_the_keys_of_hold_to_talk() {
        let check = |hold: &str, paste: &str| {
            let mut settings = Settings {
                hotkey: HotkeyBinding::parse(hold).unwrap(),
                ..Settings::default()
            };
            settings.paste_last.shortcut = HotkeyBinding::parse(paste).unwrap();
            assert_eq!(settings.paste_last_shortcut(), None, "it is off");
            settings.paste_last.enabled = true;
            let result = settings.check_paste_last();
            assert_eq!(settings.paste_last_shortcut().is_some(), result.is_ok());
            result
        };
        for (hold, paste) in [
            ("Option+Command+V", "Command+Option+V"),
            ("Left Option+Command+V", "Option+Command+V"),
            ("Fn+Control+V", "Control+V"),
            ("Option", "Option+Command+V"),
            ("Option", "Right Option+V"),
            ("Right Option", "Right Option+V"),
            ("Command", "Option+Command+V"),
            ("F9", "F9"),
        ] {
            let result = check(hold, paste);
            assert_eq!(result, Err(copy::PASTE_LAST_SAME_KEYS), "{hold}, {paste}");
        }
        for (hold, paste) in [
            // The defaults of the Mac and of Windows.
            ("Right Option", "Control+Command+V"),
            ("Right Control", "Option+Command+V"),
            // The other Option key does it.
            ("Right Option", "Option+Command+V"),
            ("Right Option", "Left Option+V"),
            ("Left Option+V", "Right Option+V"),
            ("Option+V", "Option+Command+V"),
            ("Option+Command+B", "Option+Command+V"),
            ("Control", "Option+Command+V"),
        ] {
            assert_eq!(check(hold, paste), Ok(()), "{hold}, {paste}");
        }
        // It would paste whenever somebody touches that key.
        let bare = check("Right Option", "Left Option");
        assert_eq!(bare, Err(copy::PASTE_LAST_NEEDS_KEY));
    }

    #[test]
    fn a_service_that_is_used_already_is_suggested_for_answers() {
        let service = |id: &str| ProviderConfig {
            id: id.into(),
            name: id.to_owned(),
            kind: ProviderKind::Gemini {
                model: "m".to_owned(),
                key: SecretRef::new("k"),
            },
        };
        let mut settings = Settings::default();
        settings.providers.push(ProviderConfig {
            kind: ProviderKind::LocalLlama { model: "m".into() },
            ..service("local")
        });
        assert_eq!(settings.suggested_answers(), None);
        for id in ["first", "writes", "fixes"] {
            settings.providers.push(service(id));
        }
        let suggested = |settings: &Settings| settings.suggested_answers().unwrap().0.clone();
        assert_eq!(suggested(&settings), "first");
        settings.modes[0].polish = PolishBackend::Llm("writes".into());
        assert_eq!(suggested(&settings), "writes");
        settings.fix_slips = Some("fixes".into());
        assert_eq!(suggested(&settings), "fixes");
        settings.providers.push(service(CHATGPT_ID));
        assert_eq!(suggested(&settings), CHATGPT_ID);
    }

    #[test]
    fn talking_to_onset_gets_keys_that_are_free() {
        for (hold, talk, free) in [
            ("Right Command", "Right Command", "Right Option"),
            ("Command", "Right Command", "Right Option"),
            ("Right Option", "Right Command", "Right Command"),
            ("Right Option", "Right Option", "Right Command"),
            ("Control+Space", "F9", "F9"),
        ] {
            let mut settings = Settings {
                hotkey: HotkeyBinding::parse(hold).unwrap(),
                ..Settings::default()
            };
            settings.helper.talk_shortcut = HotkeyBinding::parse(talk).unwrap();
            settings.helper.talk = true;
            settings.free_talk_shortcut();
            let free = HotkeyBinding::parse(free).unwrap();
            assert_eq!(settings.helper.talk_shortcut, free, "{hold}, {talk}");
            assert_eq!(settings.check_talk(), Ok(()));
        }
    }

    #[test]
    fn the_talk_shortcut_shares_no_keys_with_the_others() {
        let check = |hold: &str, paste: &str, talk: &str| {
            let mut settings = Settings {
                hotkey: HotkeyBinding::parse(hold).unwrap(),
                ..Settings::default()
            };
            settings.paste_last.enabled = true;
            settings.paste_last.shortcut = HotkeyBinding::parse(paste).unwrap();
            settings.helper.talk_shortcut = HotkeyBinding::parse(talk).unwrap();
            assert_eq!(settings.check_talk(), Ok(()), "it is off");
            assert_eq!(settings.talk_shortcut(), None, "it is off");
            settings.helper.talk = true;
            let result = settings.check_talk();
            assert_eq!(settings.talk_shortcut().is_some(), result.is_ok());
            result
        };
        let paste = "Control+Command+V";
        for (hold, talk) in [
            ("Right Option", "Right Command"),
            ("Right Option", "Right Control"),
            ("Right Option", "Control+Space"),
            ("Fn", "Right Command"),
            ("Control+Option+Space", "Right Command"),
        ] {
            assert_eq!(check(hold, paste, talk), Ok(()), "{hold}, {talk}");
        }
        for (hold, talk) in [
            ("Right Command", "Right Command"),
            ("Command", "Right Command"),
            ("Right Option", "Right Option+Space"),
            ("Right Command+D", "Right Command"),
            ("F9", "F9"),
        ] {
            let result = check(hold, paste, talk);
            assert_eq!(result, Err(copy::TALK_SAME_AS_HOLD), "{hold}, {talk}");
        }
        for talk in ["Control+Command+V", "Command", "Control"] {
            let result = check("Right Option", paste, talk);
            assert_eq!(result, Err(copy::TALK_SAME_AS_PASTE_LAST), "{talk}");
        }
        // Somebody who holds the other Command key means the paste.
        assert_eq!(check("Right Option", paste, "Left Command"), Ok(()));
    }

    #[test]
    fn rejects_empty_and_malformed_bindings() {
        assert_eq!(HotkeyBinding::parse(""), Err(HotkeyParseError::Empty));
        assert_eq!(HotkeyBinding::parse("   "), Err(HotkeyParseError::Empty));
        assert_eq!(
            HotkeyBinding::parse("Control++Space"),
            Err(HotkeyParseError::EmptyToken)
        );
        assert_eq!(
            HotkeyBinding::parse("+Space"),
            Err(HotkeyParseError::EmptyToken)
        );
        assert_eq!(
            HotkeyBinding::parse("Control+"),
            Err(HotkeyParseError::EmptyToken)
        );
        assert_eq!(
            HotkeyBinding::parse("Control+Banana"),
            Err(HotkeyParseError::UnknownToken("Banana".to_owned()))
        );
    }

    #[test]
    fn rejects_duplicate_and_conflicting_modifiers() {
        assert_eq!(
            HotkeyBinding::parse("Option+Option+Space"),
            Err(HotkeyParseError::DuplicateModifier(Modifier::Option))
        );
        assert_eq!(
            HotkeyBinding::parse("Option+Right Option+Space"),
            Err(HotkeyParseError::DuplicateModifier(Modifier::RightOption))
        );
        assert_eq!(
            HotkeyBinding::parse("Left Command+Right Command+K"),
            Err(HotkeyParseError::DuplicateModifier(Modifier::RightCommand))
        );
    }

    #[test]
    fn rejects_multiple_keys_reserved_keys_and_unmodified_typing_keys() {
        assert_eq!(
            HotkeyBinding::parse("Control+A+B"),
            Err(HotkeyParseError::MultipleKeys("B".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("Control+Escape"),
            Err(HotkeyParseError::ReservedKey("Escape".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("Esc"),
            Err(HotkeyParseError::ReservedKey("Esc".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("CapsLock"),
            Err(HotkeyParseError::ReservedKey("CapsLock".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("Space"),
            Err(HotkeyParseError::MissingModifier("Space".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("Shift+A"),
            Err(HotkeyParseError::MissingModifier("A".to_owned()))
        );
        assert_eq!(
            HotkeyBinding::parse("Control+Option"),
            Err(HotkeyParseError::MultipleStandaloneModifiers)
        );
    }
}
