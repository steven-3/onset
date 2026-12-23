//! Why the words of a dictation count as meant for a password field.
//!
//! macOS has one switch, secure input, that keeps typing from other apps. It counts for the whole
//! session, whoever turned it on, so on its own it does not say what the focused field takes.

/// The answer of a look that did not find an ordinary field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretField {
    /// The field takes passwords, or everything says so. Off when Onset cannot tell: the words
    /// are kept as private as for a password, and a later look that can tell takes it back.
    pub certain: bool,
    pub why: SecretWhy,
    pub holder: InputHolder,
    /// The role the app gives the focused element ("AXTextArea"). For the log.
    pub role: Option<String>,
    /// Who keeps typing private, in words for the user. `None` when the field itself takes
    /// passwords.
    pub blocked_by: Option<String>,
}

impl SecretField {
    /// The field says itself that it takes passwords.
    pub const fn password() -> Self {
        Self {
            certain: true,
            why: SecretWhy::SaysSo,
            holder: InputHolder::NotAsked,
            role: None,
            blocked_by: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretWhy {
    /// The focused element is marked as one for passwords.
    SaysSo,
    /// macOS asks for a password in a window of its own, or the screen is locked.
    SystemDialog,
    /// A terminal keeps typing private: its question for a password looks like any other line.
    Terminal,
    /// A window of another app has the keyboard while typing is private.
    OtherWindow,
    /// The app in front keeps typing private itself, and its field may be one it draws itself.
    AppInFront,
    /// The app does not say what the focused element is.
    ElementUnknown,
    /// macOS does not say which app has the keyboard.
    FocusUnknown,
    /// macOS does not say who keeps typing private.
    HolderUnknown,
}

impl SecretWhy {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SaysSo => "says_so",
            Self::SystemDialog => "system_dialog",
            Self::Terminal => "terminal",
            Self::OtherWindow => "other_window",
            Self::AppInFront => "app_in_front",
            Self::ElementUnknown => "element_unknown",
            Self::FocusUnknown => "focus_unknown",
            Self::HolderUnknown => "holder_unknown",
        }
    }
}

/// What kind of app keeps typing private. The log gets this and never the app itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputHolder {
    /// The field said enough.
    NotAsked,
    Unknown,
    System,
    Terminal,
    AppInFront,
    OtherApp,
}

impl InputHolder {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotAsked => "not_asked",
            Self::Unknown => "unknown",
            Self::System => "system",
            Self::Terminal => "terminal",
            Self::AppInFront => "app_in_front",
            Self::OtherApp => "other_app",
        }
    }
}
