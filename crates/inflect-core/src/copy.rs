//! Shared user-facing copy displayed by multiple platform shells (macOS, Windows, and future
//! shells). Platform-specific phrasing stays in each shell; identical cross-platform labels,
//! mode descriptions, status words, and delivery confirmations live here.

use crate::history::{HistoryStatus, NotPastedReason, Rewrite, RewriteOutcome};
use crate::mode::ModeKind;
use crate::model::{LanguageModels, ModelCapabilities};
use crate::provider::OwnSearch;
use crate::settings::Activation;
use crate::style::Style;

pub const STATUS_READY: &str = "Ready";
pub const STATUS_PAUSED: &str = "Paused";
pub const STATUS_LISTENING: &str = "Listening";
pub const STATUS_LISTENING_ELLIPSIS: &str = "Listening…";
pub const STATUS_TRANSCRIBING: &str = "Transcribing…";
pub const STATUS_REWRITING: &str = "Cleaning up";
pub const STATUS_INSERTING: &str = "Inserting…";
pub const STATUS_COPYING: &str = "Copying…";
pub const STATUS_NO_SPEECH_MODEL: &str = "No speech model";
pub const STATUS_NO_SPEECH_MODEL_SELECTED: &str = "No speech model selected";

pub const MICROPHONE_ACCESS_OFF: &str = "Microphone access is off";

// The button beside a sentence about trouble.
pub const OPEN_SETTINGS: &str = "Open Settings";
pub const DOWNLOAD: &str = "Download";

/// What starts a dictation. Under the state in the window.
pub fn shortcut_hint(shortcut: &str, activation: Activation) -> String {
    match activation {
        Activation::Toggle => format!("Press {shortcut} to dictate"),
        Activation::Hold | Activation::HoldAndDoubleTap => format!("Hold {shortcut} to dictate"),
    }
}

pub const CONFIRM_TEXT_INSERTED: &str = "Text inserted";
pub const CONFIRM_COPIED_TO_CLIPBOARD: &str = "Copied to clipboard";

pub const HISTORY_STATUS_NOT_PASTED: &str = "Not pasted";
/// Over "Not pasted" in History, why.
pub fn not_pasted_reason(reason: NotPastedReason, blocked_by: Option<&str>) -> String {
    match (reason, blocked_by) {
        (NotPastedReason::DeliveryFailed, _) => {
            "Onset could not paste or copy this text".to_owned()
        }
        (NotPastedReason::SecureField, Some(app)) => format!("{app} was blocking typing"),
        (NotPastedReason::SecureField, None) => {
            "Onset does not paste into password fields".to_owned()
        }
    }
}

/// In the bar, beside Copy: what became of words that were not pasted. `saved` once History
/// holds them.
pub fn not_pasted_line(reason: NotPastedReason, blocked_by: Option<&str>, saved: bool) -> String {
    let what = match (reason, blocked_by) {
        (NotPastedReason::SecureField, Some(app)) if saved => {
            return format!("{app} is blocking typing. Your words are in History.");
        }
        (NotPastedReason::SecureField, Some(app)) => {
            return format!("{app} is blocking typing.");
        }
        (NotPastedReason::SecureField, None) => "Password field",
        (NotPastedReason::DeliveryFailed, _) => "Not pasted",
    };
    if saved {
        format!("{what} · Saved in History")
    } else {
        what.to_owned()
    }
}
/// Names in `not_pasted_line` for what has none the user knows.
pub const BLOCKED_BY_SYSTEM: &str = "A macOS password window";
/// It may be the app in front as well as one behind it.
pub const BLOCKED_BY_UNKNOWN: &str = "An app";

/// The shortcut that pastes the last dictation: under it in Settings, and in the bar.
pub const PASTE_LAST_ABOUT: &str =
    "Puts your last dictation where the cursor is now. Your clipboard stays as it was.";
pub const PASTE_LAST_RECORD: &str = "Press the keys that paste your last dictation.";
pub const PASTE_LAST_NEEDS_KEY: &str = "Add a letter or another key to this shortcut.";
pub const PASTE_LAST_SAME_KEYS: &str = "Hold to dictate uses these keys. Choose other ones.";
pub const PASTE_LAST_NOTHING: &str = "No dictation to paste";

pub const HISTORY_STATUS_CANCELLED: &str = "Canceled";
pub const HISTORY_OFF: &str = "History is off";
pub const HISTORY_EMPTY_PASTE: &str = "Your first dictation will appear here.";
pub const HISTORY_EMPTY_COPY: &str = "Dictations will be copied to the clipboard.";

pub const HISTORY_UNREADABLE: &str = "Could not read recent dictations";
pub const HISTORY_NO_MATCH: &str = "No dictation has these words.";
pub const HISTORY_SEARCH: &str = "Search history";
pub const HISTORY_OLDER: &str = "Show older dictations";
pub const HISTORY_FIX: &str = "Fix a word";
pub const HISTORY_FIX_HEARD: &str = "Replace";
pub const HISTORY_FIX_MEANT: &str = "With";
pub const HISTORY_FIX_ABOUT: &str =
    "Onset remembers this spelling in Vocabulary. This dictation stays as it is.";
pub const HISTORY_FIX_NOT_FOUND: &str = "These words are not in this dictation.";
pub const HISTORY_FIX_TOO_LONG: &str = "Choose a shorter correction, up to three words.";

/// Onset took over how the person spelled a word in the text it had just typed.
pub fn learned_word(term: &str) -> String {
    format!("Learned {term}")
}
pub const UNDO: &str = "Undo";
/// Under "Write only my voice".
pub const OWN_VOICE_ABOUT: &str =
    "Leaves out the TV and quieter people. Learns your voice after each start and never saves it.";
/// The same on an iPhone, where a keyboard lives too briefly to learn the voice every time.
pub const OWN_VOICE_ABOUT_IPHONE: &str = "Leaves out the TV and quieter people once you have dictated alone twice. How your voice sounds is kept on this iPhone and deleted when you turn this off.";

/// Before its download. The speaker model has no row on the page Models, so this names it.
pub const OWN_VOICE_MODEL: &str = "Downloads Nemotron 3 Diarization (108 MB, OpenMDW 1.1 license).";

/// The help line of "Write only my voice", and whether the setting can do anything with `model`,
/// the name and the abilities of the speech model in use.
pub fn own_voice_about(
    on: bool,
    model: Option<(&str, ModelCapabilities)>,
    downloaded: bool,
) -> (String, bool) {
    match model {
        Some((name, can)) if !can.can_leave_out_others() => (
            format!("Does not work with {name}. It works with the Cohere models."),
            false,
        ),
        _ if on && !downloaded => (
            "Everybody is written down until the download is done.".to_owned(),
            true,
        ),
        _ if !downloaded => (format!("{OWN_VOICE_ABOUT} {OWN_VOICE_MODEL}"), true),
        _ => (OWN_VOICE_ABOUT.to_owned(), true),
    }
}

/// Choosing a service lets it see a dictation that may contain a correction.
pub const FIX_SLIPS_ABOUT: &str = "Onset sends text to the service only when you seem to correct yourself. \
    This adds about a second. Never audio or text from password fields.";
pub const FIX_SLIPS_OFF: &str = "Off";
pub const FIX_SLIPS_ON: &str = "On";
pub const FIX_SLIPS_PAUSED: &str = "Paused";
pub const FIX_SLIPS_CONNECT: &str = "Set up ChatGPT…";
pub const FIX_SLIPS_SAY: &str = "You say";
pub const FIX_SLIPS_TYPE: &str = "Onset types";
pub const FIX_SLIPS_SPOKEN: &str = "Meet on Tuesday, I meant Wednesday.";
pub const FIX_SLIPS_WRITTEN: &str = "Meet on Wednesday.";
pub const FIX_SLIPS_ACTIVE: &str = "Fixes your slips when you correct yourself.";
pub const FIX_SLIPS_INACTIVE: &str = "Connected. Fix my slips is off here.";

pub fn fix_slips_consent(name: &str, replaces: Option<&str>) -> String {
    let mut text = format!(
        "{name} gets your text only when you seem to correct yourself. \
         Never audio or text from password fields."
    );
    if let Some(other) = replaces {
        text.push_str(&format!(" This replaces {other}."));
    }
    text
}

/// Under "Learn from your corrections" while nothing may be kept.
pub const LEARN_NEEDS_HISTORY: &str = "Off while dictations are not saved.";

/// The last choice under "Language", for people who mix languages.
pub const ANY_LANGUAGE_LABEL: &str = "Any language";
/// Under "Language" when the speech model leaves no choice.
pub fn only_language(name: &str) -> String {
    format!("This speech model knows only {name}.")
}

pub const HISTORY_RAW: &str = "What you said";
/// In place of the words of a dictation that a password field was part of.
pub const HISTORY_HIDDEN: &str = "Kept from a password field";

pub const PAGE_HISTORY: &str = "History";
pub const PAGE_MODES: &str = "Modes";
pub const PAGE_VOCABULARY: &str = "Vocabulary";
pub const PAGE_MODELS: &str = "Models";
pub const PAGE_SETTINGS: &str = "Settings";
pub const SETTINGS_GENERAL: &str = "General";
pub const SETTINGS_HELPER: &str = "Helper";
pub const SETTINGS_PRIVACY: &str = "Privacy";
pub const SETTINGS_ABOUT: &str = "About";

pub const DAY_TODAY: &str = "Today";
pub const DAY_YESTERDAY: &str = "Yesterday";

pub const SEARCH: &str = "Search";
pub const COPY: &str = "Copy";
pub const COPIED: &str = "Copied";
pub const DELETE: &str = "Delete";
pub const CANCEL: &str = "Cancel";
pub const REMEMBER: &str = "Remember";
pub const MORE: &str = "More";
pub const SAVE: &str = "Save";
pub const DONE: &str = "Done";
pub const EDIT: &str = "Edit";
pub const TRY_AGAIN: &str = "Try again";
/// A change that was asked for in the middle of a dictation.
pub const WAIT_FOR_DICTATION: &str = "Wait until your dictation ends, then try again.";

// The page Modes.
pub const MODE_NEW: &str = "New mode";
pub const MODE_EDIT: &str = "Edit mode";
pub const MODE_CREATE: &str = "Create mode";
pub const MODE_DELETE: &str = "Delete mode";
pub const MODE_DELETE_ABOUT: &str = "Past dictations will stay as they are.";
pub const MODE_NAME: &str = "Name";
pub const MODE_INSTRUCTIONS: &str = "Instructions";
pub const MODE_REWRITE_WITH: &str = "Rewrite with";
pub const MODE_WORD_RULES: &str = "Word rules";
pub const MODE_BUILT_IN_MODEL: &str = "Built-in model";
pub const MODE_TRY: &str = "Try this mode";
pub const MODE_TRYING: &str = "Checking…";
pub const MODE_TRY_FIELD: &str = "Sample transcript";
pub const MODE_TRY_SAMPLE: &str = "Um, can we move the meeting to two PM?";
pub const MODE_TRY_RULES_ONLY: &str = "The model was not used. Word rules did the work.";

pub fn mode_try_title(mode: &str) -> String {
    format!("Try {mode}")
}

/// Under a mode that a connected service writes.
pub fn mode_sends_text(service: &str) -> String {
    format!("This mode sends text to {service}. Audio stays on {THIS_COMPUTER}.")
}

pub fn mode_try_sends_text(service: &str) -> String {
    format!("This sends the sample text to {service}.")
}

/// The first entry of every list of modes. It is no mode: the app chooses one.
pub const MODE_AUTO: &str = "Auto";
pub const MODE_AUTO_ABOUT: &str = "Picks the mode for the app you write in.";
/// The list of apps and the mode Auto uses in each.
pub const AUTO_APPS: &str = "What Auto picks";
pub const AUTO_APPS_SHOW: &str = "Show apps";
pub const AUTO_APPS_HIDE: &str = "Hide apps";
pub const AUTO_OTHER_APPS: &str = "All other apps";
/// In place of a mode in that list: the app is written to as all other apps are.
pub const AUTO_AS_OTHER_APPS: &str = "Same as other apps";
pub const AUTO_ADD_APP_ABOUT: &str = "Choose an open app to give it a mode of its own.";

/// The name of the control that sets the mode in `app`, one of that list.
pub fn auto_mode_in(app: &str) -> String {
    format!("Mode in {app}")
}

/// Above that list while `mode` is picked and the list does nothing.
pub fn auto_apps_not_in_use(mode: &str) -> String {
    format!("Not in use. {mode} is picked for every app.")
}

/// What Onset does in the app in front, under the modes of the menu: "Prompt in Terminal" on Auto,
/// where `app` is that app when it is known, and "Casual in every app" with a mode picked.
pub fn mode_in_use(auto: bool, mode: &str, app: Option<&str>) -> String {
    match (auto, app) {
        (true, Some(app)) => format!("{mode} in {app}"),
        (true, None) => MODE_AUTO_ABOUT.to_owned(),
        (false, _) => format!("{mode} in every app"),
    }
}

/// How a dictation in History got its mode: Auto picked `style` because `rule` names the app, or
/// did not because the words went to another one.
pub fn style_origin(style: Style, rule: &str, app_changed: bool) -> String {
    let style = style.name();
    if app_changed {
        format!("Not {style}: the words went to another app than the one Auto picked it for")
    } else {
        format!("Auto picked {style} for {rule}")
    }
}

/// In place of a style: the app is written to in the selected mode.
pub const STYLE_SELECTED_MODE: &str = "Selected mode";
pub const STYLE_ADD_APP: &str = "Add an app";
pub const STYLE_ADD_APP_ABOUT: &str = "Choose an open app to give it its own style.";
pub const STYLE_CHOOSE_APP: &str = "Choose app";
pub const STYLE_NO_APPS: &str = "No other open apps";

/// The name of the control that sets the style of `app`.
pub fn style_rule_name(app: &str) -> String {
    format!("Style for {app}")
}

pub fn style_remove_app(app: &str) -> String {
    format!("Remove {app}")
}

/// Apps on Windows that the built-in rule `id` names, for the line under it.
pub fn style_examples_on_windows(id: &str) -> Option<&'static str> {
    Some(match id {
        "mail" => "Outlook, Gmail, LinkedIn",
        "messages" => "WhatsApp, Telegram, Signal",
        "chat" => "Slack, Discord, Microsoft Teams",
        "terminals" => "Windows Terminal, PowerShell, Command Prompt",
        "code" => "VS Code, Cursor, Visual Studio",
        "assistants" => "ChatGPT, Claude, Codex",
        _ => return None,
    })
}

// The page Vocabulary.
pub const WORD_ADD: &str = "Add a word";
pub const WORD_EDIT: &str = "Edit word";
pub const WORD_DELETE: &str = "Delete word";
pub const WORD_FIND: &str = "Find a word";
pub const WORD_NONE_FOUND: &str = "No word has these letters.";
pub const WORD_UNREADABLE: &str = "Could not read your vocabulary";
pub const WORD_FIRST: &str = "Add your first word";
pub const WORD_FIRST_ABOUT: &str = "Add a name or phrase, then enter the ways Onset hears it. You \
     can also fix a word in History.";
pub const WORD_SPELLING: &str = "Preferred spelling";
pub const WORD_HEARD_AS: &str = "Heard as";
pub const WORD_HEARD_AS_ABOUT: &str = "Write each way Onset hears it on its own line.";
pub const WORD_LEARNED: &str = "Learned";

pub fn word_heard_as(heard: &[String]) -> String {
    format!("{WORD_HEARD_AS} {}", heard.join(", "))
}

pub fn delete_question(name: &str) -> String {
    format!("Delete {name}?")
}

pub fn word_delete_about(term: &str, heard: &[String]) -> String {
    if heard.is_empty() {
        return MODE_DELETE_ABOUT.to_owned();
    }
    let heard: Vec<String> = heard.iter().map(|it| format!("“{it}”")).collect();
    format!(
        "Onset will stop replacing {} with {term}. {MODE_DELETE_ABOUT}",
        and_list(&heard)
    )
}

/// `a`, `a and b`, `a, b and c`.
fn and_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

// The page Models.
pub const MODELS_SPEECH: &str = "Speech";
pub const MODELS_REWRITING: &str = "Rewriting on this device";
pub const MODELS_SERVICES: &str = "Connected services";
pub const MODEL_DOWNLOAD: &str = "Download";
pub const MODEL_USE: &str = "Use";
pub const MODEL_IN_USE: &str = "In use";
pub const MODEL_NEXT: &str = "Waiting for the other download";
pub const MODEL_CONNECTING: &str = "Preparing…";
pub const MODEL_CHECKING: &str = "Checking…";
pub const MODEL_DELETE: &str = "Delete model";
pub const MODEL_DELETE_ABOUT: &str = "You can download it again.";

pub fn models_speech_about(installed: bool, in_use: bool) -> &'static str {
    match (installed, in_use) {
        (_, true) => "Turns your voice into text on this device.",
        (true, false) => "Choose a speech model to start dictating.",
        (false, false) => "Onset cannot dictate yet. Download a speech model to get started.",
    }
}

pub fn models_rewriting_about(installed: LanguageModels) -> &'static str {
    match installed {
        LanguageModels::FollowInstructions => "Built-in modes work without a model.",
        LanguageModels::ForDictation => {
            "Installed. Modes you write yourself need another model. Built-in modes work without one."
        }
        LanguageModels::None => "Optional. Built-in modes work without a download.",
    }
}

/// The label beside a model's name that says when to pick it, from our own measurements. A model
/// without one is never the best choice, or was added by the user.
pub fn model_best_for(id: &str) -> Option<&'static str> {
    Some(match id {
        "cohere-transcribe-2.0-nano" => "Best for most people",
        "cohere-transcribe-2.0" => "Most accurate",
        "parakeet-unified-en-0.6b" => "Fastest",
        "whisper-large-v3-turbo" => "Most languages",
        "openwhispr-text-edit-0.8b-v1-q4_k_m" => "Best for Clean and Professional",
        "qwen3.5-4b-q4_k_m" => "Best for your own modes",
        _ => return None,
    })
}

pub const REWRITING_TIMES: &str = "Typical times for one sentence on an M4.";

/// Only the three downloads measured on the M4 have a time. Imported models keep their own details.
pub fn rewriting_model_about(id: &str, size: &str) -> Option<String> {
    let (time, modes) = match id {
        "qwen2.5-1.5b-instruct-q4_k_m" => {
            ("0.2 s", "Short instructions in modes you write yourself.")
        }
        "qwen3.5-4b-q4_k_m" => (
            "0.6 s",
            "Follows long instructions in modes you write yourself.",
        ),
        "openwhispr-text-edit-0.8b-v1-q4_k_m" => {
            ("0.2 s", "English only. Not for modes you write yourself.")
        }
        _ => return None,
    };
    Some(format!("{time} · {size} · {modes}"))
}

/// What a person reads before a model whose license asks something of them is downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelLicense {
    pub about: String,
    pub read: &'static str,
    pub page: &'static str,
}

/// `None` for a license such as Apache 2.0 or MIT, which the row of the model names or leaves out.
pub fn model_license(license: &str) -> Option<ModelLicense> {
    license.to_ascii_uppercase().starts_with("AGPL").then(|| ModelLicense {
        about: format!(
            "Its makers share this model under the {license} license. It comes from their page and \
             is not part of Onset, which has the MIT license. You may use it for free. Read the \
             license before you pass the model on or build something with it."
        ),
        read: "Read the license",
        page: "https://www.gnu.org/licenses/agpl-3.0.html",
    })
}

pub fn models_services_about(connected: bool) -> &'static str {
    if connected {
        "To rewrite text in a specific mode, choose a service in Modes."
    } else {
        "Optional. Connect a service to fix slips or rewrite text in a mode you choose."
    }
}

/// `14 languages, 528 MB`, after what the model is good at.
pub fn model_about(description: &str, languages: usize, bytes: u64) -> String {
    let languages = match languages {
        0 => String::new(),
        1 => "English, ".to_owned(),
        many => format!("{many} languages, "),
    };
    let space = if description.is_empty() { "" } else { " " };
    format!("{description}{space}{languages}{}", size_label(bytes))
}

// The sheet of a connected service.
pub const MODEL_CHANGE: &str = "Change";
pub const MODEL_SHOW_LESS: &str = "Show less";
pub const SERVICE_CONNECTED: &str = "Connected";
pub const SERVICE_SETTINGS: &str = "Connection settings";
pub const SERVICE_MANAGE: &str = "Manage";
pub const SERVICE_SETUP: &str = "Set up…";
pub const SERVICE_KEY_ABOUT: &str =
    "Connect with your API key, then choose whether to fix slips or rewrite text in a mode.";
pub const SERVICE_ADVANCED: &str = "Advanced";
pub const SERVICE_CONNECT_ONE: &str = "Connect a service";
pub const SERVICE_CONNECT_ANOTHER: &str = "Connect another service";
pub const SERVICE_CHOOSE: &str = "Choose service";
pub const SERVICE_CONNECT: &str = "Connect";
pub const SERVICE_DISCONNECT: &str = "Disconnect";
pub const SERVICE_DISCONNECT_ABOUT: &str = "Modes that use it go back to word rules.";
pub const SERVICE_NOT_USED: &str = "Not in use yet. Choose it for a mode in Modes.";
pub const SERVICE_URL: &str = "Base URL";
pub const SERVICE_KEY: &str = "API key";
pub const SERVICE_KEEP_KEY: &str = "Leave blank to keep existing key";
pub const SERVICE_MODEL: &str = "Model";
pub const SERVICE_NEEDS_URL: &str = "Enter a valid base URL.";
pub const SERVICE_NEEDS_KEY: &str = "Enter an API key to connect.";
pub const SERVICE_NEEDS_MODEL: &str = "Enter a model name.";
pub const SERVICE_TEST: &str = "Test";
pub const SERVICE_TESTING: &str = "Testing…";
pub const SERVICE_TEST_NAME: &str = "Test connection";
pub const SERVICE_TEST_ABOUT: &str = "Checks the address, the key and the model.";
pub const SERVICE_TEST_SAVE_FIRST: &str = "Save your changes before testing.";
pub const SERVICE_TEST_PASSED: &str = "Test passed";
pub const SERVICE_BAD_KEY: &str = "Bad API key";
pub const SERVICE_WRONG_MODEL: &str = "Wrong model";
pub const SERVICE_UNREACHABLE: &str = "Unreachable";
pub const SERVICE_NOT_AVAILABLE: &str = "Not available";

// The sheet of a ChatGPT plan, which is signed in to in the browser.
pub const CHATGPT_CONTINUE: &str = "Continue with ChatGPT";
pub const CHATGPT_ABOUT: &str = "Fix spoken mistakes with your ChatGPT plan.";
pub const CHATGPT_SIGNED_OUT: &str =
    "After sign-in, you choose whether to turn on Fix my slips. Onset charges nothing.";
/// For somebody who closed the page of a sign-in, of any service.
pub const BROWSER_AGAIN: &str = "Open browser again";
pub const CHATGPT_WAITING: &str = "Finish signing in to ChatGPT";
pub const CHATGPT_WAITING_ABOUT: &str =
    "Allow Onset to use your plan in the browser, then return here.";
pub const CHATGPT_PLAN_OFF: &str = "Allow Onset to use your plan";
pub const CHATGPT_PLAN_OFF_ABOUT: &str =
    "You’re signed in. Give Onset permission in your browser to continue.";
pub const CHATGPT_ALLOW_PLAN: &str = "Allow plan use";
pub const CHATGPT_SIGN_IN_AGAIN: &str = "Sign in again";
pub const CHATGPT_SIGN_IN_AGAIN_ABOUT: &str =
    "Your ChatGPT session ended. You can keep dictating while ChatGPT is off.";
pub const CHATGPT_OTHER_ACCOUNT: &str = "Use another account";
pub const CHATGPT_MANAGE_USAGE: &str = "Manage usage";
pub const CHATGPT_USAGE_PAGE: &str = "https://chatgpt.com/settings/usage";
pub const CHATGPT_LIMIT: &str = "ChatGPT usage limit reached";
pub const CHATGPT_LIMIT_ABOUT: &str =
    "You can keep dictating. Onset uses word rules until your limit resets.";
pub const CHATGPT_NOT_ELIGIBLE: &str =
    "OpenAI does not offer plan use in other apps for this ChatGPT account.";
pub const CHATGPT_PLAN_LIMITS: &str = "ChatGPT use counts toward your plan’s limits.";
pub const CHATGPT_SLIPS_COST: &str =
    "This adds about a second and counts toward your plan’s limits.";
pub const CHATGPT_TEST_ABOUT: &str = "Checks the sign-in and the model.";

pub const CHATGPT_NOT_REVOKED: &str = "Onset forgot the sign-in, but could not tell OpenAI. To end \
    it there too, disconnect Onset in ChatGPT settings.";

// Why a sign-in to ChatGPT did not end in one.
pub const CHATGPT_DECLINED: &str = "The sign-in was declined in the browser.";
pub const CHATGPT_TIMED_OUT: &str = "The browser did not come back. Try again.";
pub const CHATGPT_WRONG_ACCOUNT: &str =
    "That was another ChatGPT account. Choose Use another account to change it.";
pub const CHATGPT_SIGN_IN_FAILED: &str = "ChatGPT did not finish the sign-in. Try again.";
pub const CHATGPT_SIGN_IN_OFFLINE: &str = "OpenAI could not be reached. Try again.";
pub const CHATGPT_NOT_KEPT: &str = "The sign-in could not be saved on this computer.";

// The page in the browser after a sign-in.
pub const CHATGPT_PAGE_DONE: &str = "Onset is signed in. You can close this page.";
pub const CHATGPT_PAGE_FAILED: &str = "The sign-in did not work. Go back to Onset to try again.";
pub const CHATGPT_PAGE_OLD: &str = "This page is from another sign-in. Go back to Onset.";

pub fn service_disconnect_question(name: &str) -> String {
    format!("Disconnect {name}?")
}

/// Which modes a connected service writes.
pub fn service_rewrites(modes: &[String]) -> String {
    if modes.is_empty() {
        SERVICE_NOT_USED.to_owned()
    } else {
        format!("Rewrites {}.", and_list(modes))
    }
}

/// Under the state in the sidebar.
pub fn talk_hint(shortcut: &str, activation: Activation) -> String {
    let press = match activation {
        Activation::Hold | Activation::HoldAndDoubleTap => "Hold",
        Activation::Toggle => "Press",
    };
    format!("{press} {shortcut} to dictate")
}

// Getting the two models: the speech model Onset cannot work without, and the optional one that
// rewrites. Sizes come from `size_label`.
pub const MODEL_CANCEL_DOWNLOAD: &str = "Cancel download";
pub const MODEL_SPEECH_CONNECTING: &str = "Getting the speech model…";
pub const MODEL_SPEECH_CHECKING: &str = "Checking the speech model…";
pub const MODEL_REWRITE_CONNECTING: &str = "Getting the rewriting model…";
pub const MODEL_REWRITE_CHECKING: &str = "Checking the rewriting model…";
pub const MODEL_SPEECH_QUEUED: &str = "The speech model is next";
pub const MODEL_REWRITE_QUEUED: &str = "The rewriting model is next";
pub const MODEL_NOT_CHOSEN: &str = "Choose a speech model on the Models page";

/// A file size as people read it: `528 MB`, `1.1 GB`.
pub fn size_label(bytes: u64) -> String {
    let megabytes = bytes.div_ceil(100_000).div_ceil(10);
    if megabytes < 1000 {
        format!("{megabytes} MB")
    } else {
        format!("{:.1} GB", megabytes as f64 / 1000.0)
    }
}

pub fn model_speech_download(bytes: u64) -> String {
    format!("Download speech model ({})", size_label(bytes))
}

/// For one that is there and does not load.
pub fn model_speech_download_again(bytes: u64) -> String {
    format!("Download speech model again ({})", size_label(bytes))
}

pub fn model_speech_downloading(percent: u8) -> String {
    format!("Downloading speech model: {percent}%")
}

pub fn model_rewrite_downloading(percent: u8) -> String {
    format!("Downloading rewriting model: {percent}%")
}

/// What the first question at the first start says. `bytes` is the size of the download.
pub fn model_speech_question(bytes: u64) -> String {
    format!(
        "Welcome to Onset. Onset types what you say.\n\n\
         To do that it needs a speech model: a file that turns speech into text. The download \
         is {} and happens once. After that, your speech is turned into text on this PC, \
         without the internet.\n\n\
         Download it now?",
        size_label(bytes)
    )
}

const THIS_COMPUTER: &str = if cfg!(target_os = "windows") {
    "this PC"
} else {
    "this Mac"
};

// The language model that rewrites, for a person who has not heard of one.
pub const LANGUAGE_MODEL_OFFER: &str =
    "Your own mode needs a language model that follows its instructions.";
pub const LANGUAGE_MODEL_WITHOUT: &str = "Until you download it, simple word rules do the work. \
     They take out fillers and false starts, and reword nothing.";

/// At a mode that needs one. `None` when it is there.
pub fn language_model_needed(installed: LanguageModels) -> Option<&'static str> {
    match installed {
        LanguageModels::None => Some("Needs a language model"),
        LanguageModels::ForDictation => Some("Needs another language model"),
        LanguageModels::FollowInstructions => None,
    }
}

/// Under a connected service: when Onset uses it.
pub fn service_used_for(name: &str) -> String {
    format!(
        "Onset sends text to {name} in the modes you choose. If you turn on Fix my slips, \
         it also sends dictations that sound like corrections. If it answers your questions, it \
         gets those too. Never audio or text from password fields."
    )
}

/// Status on the Models page, including the modes the service rewrites independently.
pub fn service_usage(modes: &[String], fixes_slips: bool) -> String {
    let status = if fixes_slips {
        FIX_SLIPS_ACTIVE
    } else {
        FIX_SLIPS_INACTIVE
    };
    if modes.is_empty() {
        status.to_owned()
    } else {
        format!("{status} {}", service_rewrites(modes))
    }
}

pub fn language_model_keeps_text() -> String {
    format!("Text stays on {THIS_COMPUTER}.")
}

/// How a dictation's rewrite went, in a few words for History.
pub fn rewrite_label(rewrite: &Rewrite) -> String {
    let by = if rewrite.service {
        "by a connected service".to_owned()
    } else {
        format!("on {THIS_COMPUTER}")
    };
    let why = match &rewrite.outcome {
        RewriteOutcome::Used => return format!("Rewritten {by}"),
        RewriteOutcome::PartlyUsed => return format!("Partly rewritten {by}"),
        // One may be installed that cannot do what the mode asks for.
        RewriteOutcome::NoModel => "no language model for this mode",
        RewriteOutcome::Refused(reason) if reason == "password_field" => {
            "a password field was open"
        }
        RewriteOutcome::Refused(_) => "the rewrite did not match your words",
        RewriteOutcome::TooSlow => "the rewrite took too long",
        RewriteOutcome::ModelError => "the rewrite failed",
        RewriteOutcome::StillLoading => "the language model was still loading",
    };
    format!("Word rules only: {why}")
}

// Why the microphone cannot be used. The recording bar shows only the first sentence.
pub const MIC_NONE: &str = "No microphone found. Connect one, then try again.";
/// In place of the name of the chosen microphone.
pub const MIC_NOT_CONNECTED: &str = "Not connected";
pub const MIC_CHOSEN_GONE: &str =
    "The chosen microphone is not connected. Connect it, or choose another one in Settings.";
pub const MIC_DISCONNECTED: &str = "The microphone was disconnected. Connect it, then try again.";
pub const MIC_CHANGED: &str = "The microphone's settings changed. Try again.";
pub const MIC_BUSY: &str = "Another app is using the microphone. Close that app, then try again.";
pub const MIC_FAILED: &str = "Could not open the microphone";

// A dictation that ended before its words were known. The Windows bar shows only the first sentence.
/// The recording is being turned into text and saved.
pub const DICTATION_KEPT: &str = "Not typed: soon in the Onset menu. Your words are being saved. \
     Open the Onset menu in a moment to copy them.";
/// Nothing was heard, or nothing can be saved.
pub const DICTATION_LOST: &str = "Not typed: please say it again.";
pub const DICTATION_LOST_HISTORY_OFF: &str = "Not typed: please say it again. Onset can save \
     words like these only while History is on.";
pub const SPEECH_MODEL_NOT_LOADED: &str = "The speech model did not load. Try again.";
/// The recording waits for the model.
pub const SPEECH_MODEL_NOT_LOADED_KEPT: &str = "The speech model did not load. Your words are \
     saved in the Onset menu as soon as it does.";
/// Follows the words about the microphone.
pub const MIC_WORDS_KEPT: &str = "What you said before that is being saved. Open the Onset menu in \
     a moment to copy it.";

/// A server answered, but nothing on this computer vouches for it.
pub const NET_NOT_TRUSTED: &str = "The connection is not trusted. A security program or a wrong \
     clock on this computer may be in the way.";

/// A server answered with an error. `status` is its number, for whoever is asked for help.
pub fn net_refused(status: u16) -> String {
    format!("{NET_REFUSED} (error {status}). Try again later.")
}

/// How `net_refused` starts.
pub const NET_REFUSED: &str = "The server could not send this";

pub const UPDATE_CHECK: &str = "Check for updates";
pub const UPDATE_CHECKING: &str = "Checking for updates…";
pub const UPDATE_UP_TO_DATE: &str = "Up to date.";
pub const UPDATE_READY: &str = "Update ready";
/// The button beside "Update ready" in the Mac's menu bar popover.
pub const UPDATE_NOW: &str = "Update";
pub const UPDATE_RESTART: &str = "Restart to update";
pub const UPDATE_NEWER_FORMAT: &str =
    "This update uses a newer format. Download it from GitHub Releases.";
pub const UPDATE_OPEN_RELEASES: &str = "Open Releases";
/// The pop-up that Check for Updates… in the Mac's Onset menu opens. Its first line, above the
/// line for the step.
pub const UPDATE_CURRENT: &str = "Onset is up to date";
pub const UPDATE_STUCK: &str = "Onset could not be updated";
/// Under a download, which goes on without the pop-up.
pub const UPDATE_GOES_ON: &str =
    "You can close this. The update will be ready in Settings and in the menu bar.";
/// Under an update that is ready or being installed.
pub const UPDATE_RESTARTS: &str = "Onset restarts to install it.";
pub const UPDATE_LATER: &str = "Later";
pub const UPDATE_CLOSE: &str = "Close";
/// The new version is signed by someone else than this copy, so this copy must refuse it.
pub const UPDATE_REPLACE_BY_HAND: &str = "This copy of Onset cannot update itself. Replace it once \
     by hand: download the new version from the Releases page and put it in place of this one.";
/// The new version is in place, and Onset could not start it by itself.
pub const UPDATE_REOPEN: &str =
    "The update is installed. Quit Onset and open it again to use the new version.";
/// A click on "Check for updates" while words are being dictated.
pub const UPDATE_CHECK_WAITS: &str = "The check starts when your dictation ends.";
/// Why an update was not installed: words are not in History yet, and closing would lose them.
pub const UPDATE_DICTATION_UNSAVED: &str =
    "Onset is still saving a dictation. Try again in a moment.";

pub fn update_downloading(version: &str) -> String {
    format!("Downloading {version}…")
}

pub fn update_ready(version: &str) -> String {
    format!("{UPDATE_READY}: {version}")
}

pub fn update_installing(version: &str) -> String {
    format!("Installing {version}…")
}

/// A click on "Restart to update" while words are being dictated.
pub fn update_install_waits(version: &str) -> String {
    format!("{version} installs when your dictation ends.")
}

pub fn update_check_failed(reason: &str) -> String {
    format!("Could not check: {reason}")
}

pub fn update_download_failed(reason: &str) -> String {
    format!("Could not download the update: {reason}")
}

pub fn update_install_failed(reason: &str) -> String {
    format!("Could not install the update: {reason}")
}

/// Said once, by the first start after an update.
pub fn update_done(version: &str) -> String {
    format!("Onset is now version {version}")
}

/// One-line description for each mode kind, shown in mode lists and pickers.
pub fn mode_summary(kind: &ModeKind) -> &str {
    match kind {
        ModeKind::Raw => "Keeps fillers and false starts.",
        ModeKind::Clean => "Removes fillers and false starts.",
        ModeKind::Professional => "Corrects grammar and punctuation.",
        ModeKind::Casual => "Reads like a text message.",
        ModeKind::Prompt => {
            "Writes a clear prompt for an AI assistant, with a list where it helps."
        }
        ModeKind::Custom { instructions } => instructions.as_str(),
    }
}

/// Example output for built-in modes against the sample dictation.
pub const fn mode_example(kind: &ModeKind) -> Option<&'static str> {
    match kind {
        ModeKind::Raw => Some("um can we like move the meeting to two PM"),
        ModeKind::Clean => Some("Can we move the meeting to 2 PM?"),
        ModeKind::Professional => Some("Could we move the meeting to 2 PM?"),
        ModeKind::Casual => Some("can we move the meeting to 2 PM?"),
        ModeKind::Prompt => Some("Move the meeting to 2 PM."),
        ModeKind::Custom { .. } => None,
    }
}

/// Plain-language status label for dictations that were not delivered as pasted text.
pub const fn history_status_label(status: HistoryStatus) -> Option<&'static str> {
    match status {
        HistoryStatus::Delivered => None,
        HistoryStatus::NotPasted(_) => Some(HISTORY_STATUS_NOT_PASTED),
        HistoryStatus::Cancelled => Some(HISTORY_STATUS_CANCELLED),
    }
}

/// Delivery confirmation line shown after a dictation finishes.
pub fn format_delivery_confirmation(
    pasted: bool,
    app_name: Option<&str>,
    style: Option<Style>,
) -> String {
    let base = if pasted {
        match app_name.map(str::trim).filter(|name| !name.is_empty()) {
            Some(name) => format!("Added to {name}"),
            None => CONFIRM_TEXT_INSERTED.to_owned(),
        }
    } else {
        CONFIRM_COPIED_TO_CLIPBOARD.to_owned()
    };
    match style {
        Some(style) => format!("{} · {base}", style.name()),
        None => base,
    }
}

// The threads of T3 Code (docs/HELPER.md). `HELPER_WAITS` and its two companions follow the name of
// the thread.
pub const HELPER_WAITS: &str = "waits for you";
pub const HELPER_FINISHED: &str = "has finished";
pub const HELPER_FAILED: &str = "has failed";
pub const HELPER_UNTITLED: &str = "A thread";
pub const HELPER_OPEN: &str = "Open";
/// Opens the menu, which lists what waits.
pub const HELPER_SHOW: &str = "Show";
pub const HELPER_LATER: &str = "Later";
/// Above the threads in the menu.
pub const HELPER_WAITING: &str = "Waiting for you";

/// Several threads in one alert: "2 threads wait for you, 1 has finished". `more` are those the
/// helper only counted.
pub fn helper_count(waiting: u64, finished: u64, failed: u64, more: u64) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (count, one, many) in [
        (waiting, "waits for you", "wait for you"),
        (failed, HELPER_FAILED, "have failed"),
        (finished, HELPER_FINISHED, "have finished"),
    ] {
        if count == 0 {
            continue;
        }
        let what = if count == 1 { one } else { many };
        parts.push(match (parts.is_empty(), count) {
            (true, 1) => format!("1 thread {what}"),
            (true, _) => format!("{count} threads {what}"),
            _ => format!("{count} {what}"),
        });
    }
    if more > 0 {
        parts.push(format!("{more} more"));
    }
    parts.join(", ")
}

/// Under the threads in the menu that have a row.
pub fn helper_more(count: u64) -> String {
    format!("and {count} more")
}

/// Beside the menu bar icon, for its tooltip and for VoiceOver.
pub fn helper_waiting_count(count: u64) -> String {
    helper_count(count, 0, 0, 0)
}

pub const HELPER_ABOUT: &str = "Tells you when a thread waits for you, has finished or has failed.";
pub const HELPER_CONNECT: &str = "Connect…";
pub const HELPER_CONNECT_TITLE: &str = "Connect T3 Code";
pub const HELPER_CONNECT_ANOTHER: &str = "Another machine";
pub const HELPER_OPEN_APP: &str = "Open T3 Code";
pub const HELPER_ADDRESS: &str = "MCP URL";
pub const HELPER_ADDRESS_EXAMPLE: &str = "https://my-mac.example.ts.net/mcp";
pub const HELPER_ADDRESS_ABOUT: &str = "In T3 Code, open Settings > Sharing & access and copy the \
     MCP URL. If T3 Code runs on another machine, first turn on Tailscale HTTPS or T3 Connect there.";
pub const HELPER_ASKING: &str = "Looking for T3 Code…";
pub const HELPER_IN_BROWSER: &str = "Finish in your browser";
pub const HELPER_IN_BROWSER_ABOUT: &str = "Allow Onset to read your threads, then return here. A code it may ask for is in T3 Code, under \
     Settings > Sharing & access.";
pub const HELPER_SIGN_IN_AGAIN: &str = "Sign in again";
pub const HELPER_DISCONNECT_ABOUT: &str = "Onset stops telling you about its threads.";
pub const HELPER_NOT_REVOKED: &str = "Onset forgot the sign-in, but could not tell T3 Code. It ends \
     there within 30 days.";
/// In place of Connect where the helper cannot run.
pub const HELPER_OLD_SYSTEM: &str = "Needs macOS 14.4 or newer.";
pub const HELPER_NOT_BUILT: &str = "This development build has no helper for T3 Code. Install \
     Blood, then build Onset again.";

// How a connected machine stands, on its row.
pub const HELPER_CONNECTING: &str = "Connecting…";
pub const HELPER_SIGN_IN_NEEDED: &str = "Sign in again. T3 Code asks for this every 30 days.";
pub const HELPER_UNREACHABLE: &str = "Cannot be reached. Check that this machine is awake and \
     that T3 Code runs on it. Onset keeps trying.";
pub const HELPER_TOO_OLD: &str = "Its T3 Code is too old for this. Update T3 Code there. Onset \
     looks again every hour.";
pub const HELPER_LOCKED: &str =
    "The Keychain does not give Onset the sign-in. Unlock it, and Onset connects by itself.";

// Why a machine was not connected.
pub const HELPER_BAD_ADDRESS: &str = "This address does not work. Copy the MCP URL from T3 Code. \
     It starts with https://, or with http://localhost for T3 Code on this Mac.";
pub const HELPER_NOT_FOUND: &str =
    "T3 Code did not answer. Check the MCP URL, that T3 Code is open there, and your connection.";
pub const HELPER_DENIED: &str = "The sign-in was declined in the browser.";
pub const HELPER_TIMED_OUT: &str = "The browser did not come back. Try again.";
pub const HELPER_NO_TOKEN: &str = "T3 Code did not finish the sign-in. Try again.";
pub const HELPER_TOO_MANY: &str = "Onset follows at most 16 machines. Disconnect one first.";
pub const HELPER_KEYCHAIN: &str =
    "The sign-in could not be saved in the Keychain. Unlock it, then try again.";
pub const HELPER_BAD_COMMAND: &str = "Something went wrong in Onset. Try again.";

pub fn helper_connected(name: &str) -> String {
    format!("Connected to {name}")
}

// What the user asks about their threads and says to one (docs/HELPER.md).
pub const THREADS_LOOKING: &str = "Looking…";
pub const THREADS_NOT_CONNECTED: &str = "No T3 Code is connected";
pub const THREADS_NOT_CONNECTED_ABOUT: &str = "Connect it on the Buddy page.";
pub const THREADS_NO_REPLY: &str = "T3 Code did not answer";
pub const THREADS_NO_REPLY_ABOUT: &str =
    "Check that the machine is awake and that T3 Code runs on it.";
pub const THREADS_ALL: &str = "Your agents";
pub const THREADS_NONE: &str = "Nothing is running or waiting";
pub const THREADS_WORKING: &str = "Running now";
pub const THREADS_NONE_WORKING: &str = "Nothing is running";
pub const THREADS_FINISHED: &str = "Finished today";
pub const THREADS_NONE_FINISHED: &str = "Nothing has finished today";
pub const THREADS_FAILED: &str = "Failed today";
pub const THREADS_NONE_FAILED: &str = "Nothing has failed today";
pub const THREADS_TODAY: &str = "Your agents today";
pub const THREADS_NONE_TODAY: &str = "Your agents did nothing today";
pub const THREADS_IS_WORKING: &str = "Runs";
pub const THREADS_IS_APPROVAL: &str = "Approval";
pub const THREADS_IS_FINISHED: &str = "Finished";
pub const THREADS_IS_FAILED: &str = "Failed";
pub const THREADS_IS_STOPPED: &str = "Stopped";
pub const THREADS_IS_IDLE: &str = "Not started";
pub const THREADS_STILL_WORKS: &str = "still runs";
pub const THREADS_NEEDS_APPROVAL: &str = "needs your approval";
pub const THREADS_WAS_STOPPED: &str = "was stopped";
pub const THREADS_NOT_STARTED: &str = "has not started";
pub const THREADS_WHICH: &str = "Which one?";
pub const THREADS_NO_WORDS: &str = "Nothing is written in this thread yet.";
pub const THREADS_NO_WRITING: &str = "Buddy cannot write to this one";
pub const THREADS_NO_WRITING_ABOUT: &str = "Only threads in T3 Code take messages from Buddy.";
pub const THREADS_WRITING_OFF: &str = "Buddy may only read your threads";
pub const THREADS_WRITING_OFF_ABOUT: &str =
    "Turn on “Let Buddy answer threads” on the Buddy page. Nothing was sent.";
pub const THREADS_NOT_ALLOWED: &str = "T3 Code has not allowed Buddy to write";
pub const THREADS_NOT_ALLOWED_ABOUT: &str = "Allow it in your browser and pick Full access there. With less, Buddy can only write to threads that ask before they act.";
pub const THREADS_ALLOW: &str = "Allow in browser";
pub const THREADS_MAY_WRITE: &str = "Buddy may write to its threads.";
pub const THREADS_MAY_WRITE_LITTLE: &str = "Buddy may only write to threads that ask before they act. Allow it again and pick Full access.";
pub const THREADS_IN_BROWSER: &str = "Continue in your browser and pick Full access there.";
pub const THREADS_MAY_READ: &str =
    "Buddy may only read its threads until you allow more in your browser.";
pub const THREADS_READ_ONLY: &str =
    "T3 Code only allowed reading. Allow it again and pick Full access.";
pub const THREADS_ASKS_SEVERAL: &str = "asks several questions";
pub const THREADS_ASKS_SEVERAL_ABOUT: &str = "Answer them in T3 Code.";
pub const THREADS_SEND: &str = "Send";
pub const THREADS_SEND_AGAIN: &str = "Send again";
pub const THREADS_CANCEL: &str = "Cancel";
pub const THREADS_ANSWER: &str = "Answer";
pub const THREADS_PICK_ONE: &str = "Pick one of its answers.";
pub const THREADS_EMPTY: &str = "Write something first.";
pub const THREADS_TOO_LONG: &str = "This is too long for one message.";
pub const THREADS_SENDING: &str = "Sending…";
pub const THREADS_STARTED: &str = "The thread runs now.";
pub const THREADS_STEERED: &str = "The agent reads it while it works.";
pub const THREADS_QUEUED: &str = "The agent reads it when its turn ends.";
pub const THREADS_ANSWERED: &str = "The agent goes on with your answer.";
pub const THREADS_SIGN_IN_ENDED: &str =
    "The permission to write has ended. Allow it again and pick Full access.";
pub const THREADS_TOO_LITTLE: &str =
    "This thread may do more than T3 Code lets Buddy do. Allow it again and pick Full access.";
pub const THREADS_GONE: &str = "The thread is gone. Copy your message before you cancel.";
pub const THREADS_ANSWERED_ALREADY: &str =
    "Its question was already answered. You can send this as a message.";
pub const THREADS_ANSWERED_LIKELY: &str =
    "Its question is answered, most likely with this. Look there first.";
pub const THREADS_ANSWERED_SAME: &str = "This most likely arrived. Change it to send it.";
pub const THREADS_CLOSED: &str = "You closed your message. Copy it if you still need it.";
pub const THREADS_REFUSED: &str = "T3 Code did not take it. You can write it there.";
pub const THREADS_TOO_LATE: &str = "T3 Code did not answer in time. Nothing was sent.";
pub const THREADS_UNSURE_ABOUT: &str =
    "T3 Code did not answer. Your message may have arrived, so look there first.";
/// How long something takes or is ago, for a narrow column.
pub fn threads_span(ms: u64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        0 => "now".to_owned(),
        1..60 => format!("{minutes} min"),
        60..1440 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1440),
    }
}
/// A machine that is missing in a list.
pub fn threads_silent(name: &str) -> String {
    format!("{name} did not answer")
}
/// Above the threads to choose from.
pub fn threads_no_name(name: &str) -> String {
    format!("No thread is called “{name}”")
}
/// Above the text of a message that waits for Send.
pub fn threads_send_to(title: &str) -> String {
    format!("Send to “{title}”?")
}
/// The same for the answer to a question.
pub fn threads_answer_to(title: &str) -> String {
    format!("Answer “{title}”?")
}
pub fn threads_sent_to(title: &str) -> String {
    format!("Sent to “{title}”")
}
/// Above a message that did not go out.
pub fn threads_not_sent_to(title: &str) -> String {
    format!("Not sent to “{title}”")
}
/// Above one that nobody answered for.
pub fn threads_unsure_to(title: &str) -> String {
    format!("Did “{title}” get it?")
}

// What Onset is connected to, one row each (docs/HELPER.md).
pub const HELPER_ALERTS: &str = "Alerts";
pub const HELPER_ALERTS_ABOUT: &str =
    "Buddy tells you about threads in T3 Code and sessions in a terminal.";
pub const CONNECTION_T3_CODE: &str = "T3 Code";
pub const CONNECTION_T3_CODE_ABOUT: &str =
    "Tells you when a thread waits for you, has finished or has failed.";
pub const CONNECTION_CALENDAR: &str = "Calendar";
pub const CONNECTION_CALENDAR_ABOUT: &str = "Tells you before events, flights and early starts.";
pub const CONNECTION_REMINDERS: &str = "Reminders";
pub const CONNECTION_REMINDERS_ABOUT: &str = "Tells you when a reminder is due.";
pub const CONNECTION_CLAUDE_CODE: &str = "Claude Code";
pub const CONNECTION_CODEX: &str = "Codex";
pub const CONNECTION_AGENT_ABOUT: &str =
    "Tells you when a session in a terminal waits for you, has finished or has failed.";
pub const CONNECTION_AGENT_NOT_ALLOWED: &str = "At its next start Codex asks about new hooks. Choose “Trust all and continue”, or review them first.";
pub const CONNECTION_AGENT_PARTLY: &str =
    "Another folder with settings was found. Connect again to add it.";
pub const CONNECTION_AGENT_HOOKS_OFF: &str =
    "Its settings turn all hooks off with “disableAllHooks”, so Onset hears nothing.";
pub const CONNECTION_AGENT_UNREADABLE: &str = "Its settings file has a mistake in it, so Onset left it as it is. Repair it, then connect again.";
pub const CONNECTION_AGENT_NOT_WRITTEN: &str =
    "Onset could not write its settings file. Check that you may change it, then try again.";
pub const CONNECTION_GROK: &str = "Grok";
pub const CONNECTION_GROK_ABOUT: &str = "Answers your questions, with your own xAI key.";
pub const CONNECTION_GROK_ANSWERS: &str = "Answers your questions.";
pub const CONNECTION_GROK_NOT_ASKED: &str = "Connected. Choose it above to ask it.";
pub const CONNECTION_GROK_BOT: &str = "Grok Bot";
pub const CONNECTION_GROK_BOT_ABOUT: &str =
    "Say “ask Grok Bot” and your question. It opens there, ready to send.";
pub const CONNECTION_SEARCH: &str = "Web search";
pub const CONNECTION_SEARCH_ABOUT: &str =
    "Lets Buddy look things up, whichever service answers, with your own Parallel key.";
pub const CONNECTION_SEARCH_ON: &str = "Buddy looks things up with Parallel.";
pub const CONNECTION_SEARCH_REFUSED: &str = "Parallel did not take your key. Enter another one.";
pub const CONNECTION_SEARCH_NO_CREDIT: &str =
    "Your Parallel account has no credit left, so Buddy cannot look things up.";
pub const SEARCH_KEY_ABOUT: &str = "When a question needs something new, Parallel gets a few search words for it, and nothing about your day. Your key stays in your Keychain.";
pub const SEARCH_GET_KEY: &str = "Get a key from Parallel";
pub const SEARCH_KEY_PAGE: &str = "https://platform.parallel.ai";
pub const SEARCH_TEST_ABOUT: &str = "Searches for one word with your key.";
pub const SEARCH_DISCONNECT_ABOUT: &str = "Your key is deleted from the Keychain.";
// After the name of an agent, for “is Codex done?”.
pub const ASK_AGENT_NONE: &str = "has no open session";
pub const ASK_NO_AGENTS: &str = "No agent is connected";
/// For an assistant that takes no question from another app.
pub const HAND_OVER_COPIED: &str = "Your question is copied.";
pub const ASK_GROK_BOT_EMPTY: &str = "What should Onset ask Grok Bot?";
pub const ASK_GROK_BOT_EMPTY_ABOUT: &str = "Say “ask Grok Bot what is new today”.";

/// A connection whose program is not installed.
pub fn connection_missing(name: &str) -> String {
    format!("{name} is not on this Mac.")
}

/// The programs that are not here share one line under the connections.
pub fn connections_missing(names: &[String]) -> String {
    let once = if names.len() == 1 {
        "it is"
    } else {
        "they are"
    };
    format!(
        "Buddy also works with {} once {once} on this Mac.",
        and_list(names)
    )
}

/// The user asked for an agent or an app that Onset does not know yet.
pub fn ask_not_connected(name: &str) -> String {
    format!("{name} is not connected")
}

/// With several machines, of which some may be asleep.
pub fn connection_machines(connected: u64, all: u64) -> String {
    if connected == all {
        format!("{all} machines connected")
    } else {
        format!("{connected} of {all} machines connected")
    }
}

// What is coming up in the calendar and the reminders (docs/HELPER.md). The words after a title go on
// from it: "Design review in 10 minutes".
pub const AGENDA_JOIN: &str = "Join";
pub const AGENDA_DONE: &str = "Done";
/// Stands in the small menu of a card.
pub const AGENDA_STOP: &str = "Don’t tell me this kind";
pub const AGENDA_MORE: &str = "More";
/// Events and reminders without a title.
pub const AGENDA_EVENT: &str = "An event";
pub const AGENDA_REMINDER: &str = "A reminder";
pub const AGENDA_TODAY: &str = "today";
pub const AGENDA_BED: &str = "Maybe head to bed.";
pub const AGENDA_BREAK: &str = "Maybe take a break before you go.";
/// Above the list in the menu, and the days in it.
pub const AGENDA_COMING: &str = "Coming up";
pub const AGENDA_DAY: &str = "Today";
pub const AGENDA_TOMORROW: &str = "Tomorrow";
pub const AGENDA_OFF: &str = "Buddy won’t show these alerts";

pub fn agenda_off_about(setting: &str) -> String {
    format!("To get it back, turn on “{setting}” in Settings.")
}

/// "7:10" or "7:10 AM", from the minute of the day.
pub fn clock_time(minute: u32, twelve_hours: bool) -> String {
    let (hour, minute) = (minute / 60, minute % 60);
    if !twelve_hours {
        return format!("{hour}:{minute:02}");
    }
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
}

fn agenda_minutes(minutes: u64) -> String {
    let some = |count: u64, unit: &str| {
        let ending = if count == 1 { "" } else { "s" };
        format!("{count} {unit}{ending}")
    };
    match (minutes / 60, minutes % 60) {
        (0, minutes) => some(minutes, "minute"),
        (hours, 0) => some(hours, "hour"),
        // Nobody counts the minutes of something that far away.
        (hours @ 2.., minutes) => some(hours + u64::from(minutes >= 30), "hour"),
        (hours, minutes) => format!("{} {}", some(hours, "hour"), some(minutes, "minute")),
    }
}

pub fn agenda_in(minutes: u64) -> String {
    match minutes {
        0 => "starts now".to_owned(),
        _ => format!("in {}", agenda_minutes(minutes)),
    }
}

pub fn agenda_started(minutes: u64) -> String {
    match minutes {
        0 => "starts now".to_owned(),
        _ => format!("started {} ago", agenda_minutes(minutes)),
    }
}

pub fn agenda_at(clock: &str, tomorrow: bool) -> String {
    let day = if tomorrow { " tomorrow" } else { "" };
    format!("at {clock}{day}")
}

pub fn agenda_flight(clock: &str, minutes: u64) -> String {
    format!("at {clock}, {}", agenda_in(minutes))
}

pub fn agenda_due_today(count: u64) -> String {
    format!("{count} reminders for today")
}

/// Three or more at the same moment, in one card.
pub fn agenda_several(events: u64, reminders: u64) -> String {
    let some = |count: u64, one: &str| match count {
        1 => format!("1 {one}"),
        _ => format!("{count} {one}s"),
    };
    match (events, reminders) {
        (_, 0) => format!("{} soon", some(events, "event")),
        (0, _) => format!("{} for now", some(reminders, "reminder")),
        _ => format!(
            "{} and {}",
            some(events, "event"),
            some(reminders, "reminder")
        ),
    }
}

// The switches for both, in Settings.
pub const AGENDA_ABOUT: &str =
    "Tells you at the right moment. Stays on this Mac unless a service answers your questions.";
pub const AGENDA_ALLOW: &str = "Allow…";
pub const AGENDA_SYSTEM_SETTINGS: &str = "Open System Settings";
pub const AGENDA_ASKING: &str = "macOS asks you now whether Onset may read it.";
pub const AGENDA_CALENDAR_UNASKED: &str = "macOS has to allow Onset to read your calendars.";
pub const AGENDA_CALENDAR_REFUSED: &str = "macOS does not let Onset read your calendars. Allow \
     full access for Onset in System Settings.";
pub const AGENDA_CALENDAR_LIMITED: &str = "Onset may only add events, not read them. Allow full \
     access for Onset in System Settings.";
pub const AGENDA_REMINDERS_UNASKED: &str = "macOS has to allow Onset to read your reminders.";
pub const AGENDA_REMINDERS_REFUSED: &str = "macOS does not let Onset read your reminders. Allow \
     it for Onset in System Settings.";
pub const AGENDA_NOT_DONE: &str = "The reminder could not be marked as done. Open Reminders and \
     try there.";

// Talking to Blood Buddy (docs/HELPER.md): its settings, and the cards that answer.
pub const BUDDY_NAME: &str = "Blood Buddy";
pub const BUDDY_KEEP_OPEN: &str = "Keep open";
pub const BUDDY_UNPIN: &str = "Unpin";
pub const BUDDY_FOLLOW_UP: &str = "Follow up…";
/// The first card of a live chat, and its field.
pub const CHAT_OPEN: &str = "What’s on your mind?";
pub const CHAT_FIELD: &str = "Talk or type…";
pub const BUDDY_SEND: &str = "Send";
pub const BUDDY_ANSWERING: &str = "Answering";
pub const TALK_TO_ONSET: &str = "Talk to Blood Buddy";
pub const TALK_ABOUT: &str = "Try “what’s next” or “remind me at 5 to call the bank”. Never typed, and only kept with Save conversations on.";
pub const TALK_RECORD: &str = "Press the keys you want to hold while you talk to Buddy.";
pub const TALK_SAME_AS_HOLD: &str =
    "Hold to dictate and Talk to Blood Buddy would share keys. Choose other ones.";
pub const TALK_SAME_AS_PASTE_LAST: &str =
    "Paste last dictation and Talk to Blood Buddy would share keys. Choose other ones.";
/// Under "Answer questions" while no service is chosen.
pub const ANSWERS_ABOUT: &str = "For anything but your day, reminders, the weather, pictures and places, Buddy asks a service you connect. Without one, those questions stay on this Mac.";
/// The service that most people have an account for comes first.
pub const ANSWERS_CONNECT: &str = "Connect ChatGPT…";
pub const ANSWERS_OTHER: &str = "Other service";
/// In the sheet of a service, once it was connected to answer.
pub const ANSWERS_ON: &str = "Buddy can answer your questions now.";

/// Chooses a service that is connected already.
pub fn answers_use(service: &str) -> String {
    format!("Use {service}")
}

/// How to call Buddy, wherever that helps.
pub fn ask_hint(shortcut: &str) -> String {
    format!("Hold {shortcut} to ask Buddy")
}

/// How to find the live chat, on the Buddy page.
pub fn chat_hint(shortcut: &str) -> String {
    format!(
        "Press {shortcut} twice for a live chat. Buddy keeps listening until you press it again."
    )
}

pub fn chat_open_about(shortcut: &str) -> String {
    format!("Talk, or type below. Press {shortcut} to end.")
}

pub fn answers_with(service: &str) -> String {
    format!("Answer questions with {service}")
}

/// All that a question sends, before and after the switch is on. `own` is how the service searches
/// by itself, and `search` the name of the connected web search, which takes its place.
pub fn answers_consent(service: &str, own: OwnSearch, search: Option<&str>) -> String {
    if let Some(name) = search {
        return format!(
            "{service} gets the words of your question and the time. \
             When something has to be looked up, {name} gets a few search words for it, and {service} \
             the pages that it finds. \
             Only when the question is about your day, {service} also gets the titles and times of \
             your events and reminders for the next two weeks and the titles of waiting threads, and then nothing is searched. \
             The questions of the last two hours go along with their answers, and so does what you told Buddy \
             to remember. What Buddy did on your Mac or said about your day goes along only when you go on with \
             it, and once it was about your day, those titles and times go again. When you let Buddy see the window in front, \
             a question about your screen also sends the text of that window, and then nothing is searched."
        );
    }
    let gets = match own {
        OwnSearch::No => format!(
            "{service} gets the words of your question and the time. It cannot search the web."
        ),
        OwnSearch::Included => format!(
            "{service} gets the words of your question and the time, and may search the web for the answer."
        ),
        OwnSearch::Paid => format!(
            "{service} gets the words of your question and the time, and may search the web for the answer. \
             The searches are paid with your own {service} account."
        ),
    };
    let (not_then, not_searched) = if own == OwnSearch::No {
        ("", "")
    } else {
        (
            ", and then it may not search",
            ", and then nothing is searched",
        )
    };
    format!(
        "{gets} \
         Only when the question is about your day, it also gets the titles and times of your events \
         and reminders for the next two weeks and the titles of waiting threads{not_then}. \
         The questions of the last two hours go along with their answers, and so does what you told Buddy \
         to remember. What Buddy did on your Mac or said about your day goes along only when you go on with \
         it, and once it was about your day, those titles and times go again. When you let Buddy see the window in front, \
         a question about your screen also sends the text of that window{not_searched}."
    )
}

/// Before the first question about the screen.
pub const ASK_REMINDER_PLACE: &str = "I can’t tell where you are";
pub const ASK_REMINDER_PLACE_ABOUT: &str = "Say a time instead, such as “at 6”.";
pub const ASK_WINDOW: &str = "Can I look at this window?";
pub const ASK_WINDOW_ALLOW: &str = "Let Buddy look";
pub const ASK_THINKING: &str = "Thinking…";
/// While the service searches the web for an answer.
pub const ASK_SEARCHING: &str = "Looking it up…";
/// Behind an answer that could not be looked up.
pub const ASK_SEARCH_FAILED: &str = "The web search did not work, so this may be out of date.";
pub const ASK_NOT_HEARD: &str = "Buddy missed that. Try again.";
pub const ASK_NOTHING_WAITS: &str = "Nothing is waiting for you";
pub const ASK_NOTHING_NEXT: &str = "Nothing is coming up";
pub const ASK_NOTHING_TODAY: &str = "Nothing more today";
pub const ASK_NOTHING_TOMORROW: &str = "Nothing tomorrow";
pub const ASK_NOTHING_OPEN: &str = "Nothing is open";
pub const ASK_NOTHING_FORGOTTEN: &str = "Nothing that Buddy knows of";
pub const ASK_NEXT: &str = "Coming up";
pub const ASK_TODAY: &str = "Today";
pub const ASK_TOMORROW: &str = "Tomorrow";
pub const ASK_THIS_WEEK: &str = "This week";
pub const ASK_NEXT_WEEK: &str = "Next week";
pub const ASK_THIS_WEEKEND: &str = "This weekend";
pub const ASK_NEXT_WEEKEND: &str = "Next weekend";
pub const ASK_ALL_DAY: &str = "All day";
/// On a day without events, and on one without reminders when only those are known.
pub const ASK_FREE: &str = "Free";
pub const ASK_NO_REMINDERS: &str = "No reminders";
/// In a small visual of an answer. The last three are for VoiceOver.
pub const BOARD_YES: &str = "Yes";
pub const BOARD_NO: &str = "No";
pub const BOARD_PICK: &str = "recommended";
pub const BOARD_DONE: &str = "done";
pub const BOARD_NOW: &str = "now";
pub const ASK_OPEN: &str = "Still open";
pub const ASK_FORGOTTEN: &str = "Don’t forget";
/// In place of a time, before a thread and before a reminder of an earlier day.
pub const ASK_WAITS: &str = "Waits";
pub const ASK_YESTERDAY: &str = "Yesterday";
/// Before anything can be listed.
pub const ASK_NO_SOURCES: &str = "Buddy can’t see your day yet";
pub const ASK_NO_SOURCES_ABOUT: &str = "Turn on your calendar or reminders on the Buddy page.";
pub const ASK_SETTINGS: &str = "Open Buddy";

pub const ASK_REMINDER_UNTITLED: &str = "Reminder";
pub const ASK_REMINDER_ADDED: &str = "Added to Reminders.";
pub const ASK_REMINDER_NO_TIME: &str =
    "Added to Reminders without a time. Say “at 5” or “in 20 minutes” to get one.";
pub const ASK_REMINDER_EMPTY: &str = "What should Buddy remind you of?";
pub const ASK_REMINDER_EMPTY_ABOUT: &str = "Say “remind me at 5 to call the bank”.";
pub const ASK_REMINDER_REPEATS: &str = "Buddy can set a one-time reminder";
pub const ASK_REMINDER_REPEATS_ABOUT: &str = "Add one that repeats in Reminders.";
pub const ASK_REMINDER_REFUSED: &str = "macOS does not let Onset use Reminders";
pub const ASK_REMINDER_REFUSED_ABOUT: &str = "Allow it in System Settings, then say it again.";
pub const ASK_REMINDER_FAILED: &str = "The reminder could not be added";
pub const ASK_REMINDER_REMOVED: &str = "Reminder removed";
pub const ASK_REMINDER_NOT_REMOVED: &str = "The reminder could not be removed";

/// Events that Buddy adds.
pub const ASK_EVENT_ADDED: &str = "Added to Calendar.";
pub const ASK_EVENT_ADDED_ALL_DAY: &str = "Added to Calendar, all day.";
pub const ASK_EVENT_WHEN: &str = "When is it?";
pub const ASK_EVENT_CLOCK: &str = "What time does it start?";
pub const ASK_EVENT_DAY: &str = "On which day?";
pub const ASK_EVENT_OVER: &str = "That time is over today";
pub const ASK_EVENT_SAY_WHEN: &str = "tomorrow at 1";
pub const ASK_EVENT_SAY_CLOCK: &str = "at 1";
pub const ASK_EVENT_SAY_DAY: &str = "tomorrow";
pub const ASK_EVENT_EMPTY: &str = "What should Buddy put on your calendar?";
pub const ASK_EVENT_EMPTY_ABOUT: &str = "Say “put lunch with Ada on my calendar tomorrow at 1”.";
pub const ASK_EVENT_REPEATS: &str = "Buddy can add a one-time event";
pub const ASK_EVENT_REPEATS_ABOUT: &str = "Add one that repeats in Calendar.";
pub const ASK_EVENT_OFF: &str = "Buddy can’t use your calendar yet";
pub const ASK_EVENT_OFF_ABOUT: &str = "Turn on your calendar on the Buddy page, then say it again.";
pub const ASK_EVENT_REFUSED: &str = "macOS does not let Onset use your calendar";
pub const ASK_EVENT_REFUSED_ABOUT: &str = "The Buddy page shows how to allow it.";
pub const ASK_EVENT_FAILED: &str = "The event could not be added";
pub const ASK_EVENT_REMOVED: &str = "Event removed";
pub const ASK_EVENT_NOT_REMOVED: &str = "The event could not be removed";

/// Apps that Buddy opens.
pub const ASK_APP_NONE_ABOUT: &str = "For a website, say its address, such as “open github.com”.";
pub const ASK_APP_FAILED: &str = "The app did not open";
pub const ASK_NOTHING_TO_UNDO: &str = "Nothing to undo";

pub const ASK_SHOT_SAVED: &str = "Screenshot saved";
pub const ASK_SHOT_COPIED: &str = "Screenshot copied to clipboard";
pub const ASK_SHOT_FAILED: &str = "The screenshot did not work";
pub const ASK_SHOT_REFUSED: &str = "macOS does not let Onset take screenshots";
pub const ASK_SHOT_REFUSED_ABOUT: &str =
    "Allow Onset under Screen Recording in System Settings, then say it again.";

/// Instead of the weather, a picture or a map.
pub const LOOK_FAILED: &str = "Buddy couldn’t look that up";

// The weather, which comes from Open-Meteo

/// Its terms ask for these words, as a link.
pub const WEATHER_CREDIT: &str = "Weather data by Open-Meteo.com";
pub const WEATHER_WHERE: &str = "Where?";
pub const WEATHER_WHERE_ABOUT: &str =
    "Say the name of the place. Buddy remembers the last one, and never looks where you are.";
pub const WEATHER_TOO_FAR: &str = "The forecast ends before that";
pub const WEATHER_TOO_FAR_ABOUT: &str = "Buddy can look two weeks ahead.";

/// The sky by the code of the WMO that Open-Meteo gives.
pub fn weather_sky(code: u64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        45 | 48 => "Fog",
        51 | 53 | 55 | 56 | 57 => "Drizzle",
        61 | 63 | 65 | 66 | 67 => "Rain",
        71 | 73 | 75 | 77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95 | 96 | 99 => "Thunderstorms",
        _ => "Cloudy",
    }
}

/// How likely it is to rain or snow, in percent.
pub fn weather_chance(percent: u64, snow: bool) -> String {
    let what = if snow { "Snow" } else { "Rain" };
    match percent {
        60.. => format!("{what} is likely ({percent}%)."),
        20..=59 => format!("{what} is possible ({percent}%)."),
        _ => format!("No {} expected.", what.to_lowercase()),
    }
}

pub fn weather_range(low: &str, high: &str) -> String {
    format!("{low} to {high}.")
}

/// "Lisbon, Portugal · Tomorrow"
pub fn weather_on(place: &str, day: &str) -> String {
    format!("{place} · {day}")
}

/// Nothing has this name.
pub fn weather_unknown(place: &str) -> String {
    format!("Buddy found no place called {place}")
}

// Pictures, which come from Wikipedia

/// No page with this name has a picture that may be shown.
pub fn picture_unknown(subject: &str) -> String {
    format!("Buddy found no picture of {subject}")
}
pub const PICTURE_SOURCE: &str = "Wikipedia";
pub const PICTURE_UNKNOWN_ABOUT: &str = "He looks for a page on Wikipedia with that name.";

/// Who made it and under which licence, below the picture.
pub fn picture_credit(by: &str, licence: &str) -> String {
    if by.is_empty() {
        format!("{licence} · Wikipedia")
    } else {
        format!("{by} · {licence} · Wikipedia")
    }
}

/// What a click on it does, and all that is written below it.
pub fn picture_label(title: &str, credit: &str) -> String {
    format!("Open {title} on Wikipedia. Picture: {credit}")
}

// Maps, which come from Apple

/// "Sushi · Lisbon"
pub fn map_title(what: &str, place: &str) -> String {
    format!("{what} · {place}")
}

pub fn map_found(places: u64) -> String {
    if places == 1 {
        "1 place from Apple Maps".into()
    } else {
        format!("{places} places from Apple Maps")
    }
}

/// What a click on a place does.
pub fn map_open(place: &str) -> String {
    format!("Open {place} in Maps")
}

/// The maps know nothing like it. `what` is empty for the place itself.
pub fn map_unknown(what: &str, place: &str) -> String {
    if what.is_empty() {
        weather_unknown(place)
    } else {
        format!("Buddy found no {what} in {place}")
    }
}
pub const MAP_WHERE_ABOUT: &str = "Say the name of the place. Buddy never looks where you are.";

// The last screenshot that Buddy took

pub const SHOT_LAST: &str = "Your last screenshot";
pub const SHOT_NONE: &str = "No screenshot yet";
pub const SHOT_NONE_ABOUT: &str =
    "Buddy knows only the ones he took since Onset started. Say “take a screenshot”.";
pub const SHOT_GONE: &str = "The last screenshot is gone";
pub const SHOT_GONE_ABOUT: &str = "It was moved, renamed or deleted since Buddy took it.";

/// What a click on it does.
pub fn shot_label(name: &str) -> String {
    format!("Show {name} in the Finder")
}

// What the user dictated before, found in History on this computer

pub const RECALL_LAST: &str = "Your last dictation";
pub const RECALL_COPIED: &str = "Your last dictation is copied";
pub const RECALL_COPY_FAILED: &str = "Buddy couldn’t copy it";
pub const RECALL_COPY_ONE: &str = "A click copies it.";
pub const RECALL_COPY_SOME: &str = "A click copies one.";
pub const RECALL_NEWEST: &str = "These are the newest. A click copies one.";
pub const RECALL_NONE_ABOUT: &str = "Buddy looked in History, on this Mac.";
pub const RECALL_OFF_ABOUT: &str =
    "Buddy finds what you dictated only with “Save history” on, in Settings.";
pub const RECALL_HIDDEN: &str = "Buddy doesn’t show your last dictation";
pub const RECALL_HIDDEN_ABOUT: &str = "You made it at a password field. It is on the History page.";

// The state of the Mac, and its switches

pub const MAC_NAME: &str = "This Mac";
pub const MAC_BATTERY: &str = "Battery";
pub const MAC_STORAGE: &str = "Storage";
pub const MAC_VOLUME: &str = "Volume";
pub const MAC_MUTED: &str = "Muted";
pub const MAC_NO_BATTERY: &str = "This Mac has no battery";
pub const MAC_PLUGGED_IN: &str = "Plugged in, not charging.";
pub const MAC_FULL: &str = "Plugged in and full.";
pub const MAC_CHARGING: &str = "Charging.";
pub const MAC_ON_BATTERY: &str = "Not plugged in.";
pub const MAC_NO_VOLUME: &str = "Buddy can’t change the volume here";
pub const MAC_NO_VOLUME_ABOUT: &str =
    "The sound goes to something with a volume of its own, such as a display.";
pub const MAC_WIFI: &str = "Buddy can’t see which Wi-Fi this is";
pub const MAC_WIFI_ABOUT: &str = "macOS tells the name only to apps that may know where you are, and Buddy never asks for that. The Wi-Fi menu shows it.";
pub const MUSIC_PLAYING: &str = "Playing";
pub const MUSIC_PAUSED: &str = "Paused";
pub const MUSIC_NEXT: &str = "Next song";
pub const MUSIC_PREVIOUS: &str = "Previous song";
pub const MUSIC_NOT_OPEN: &str = "Neither Music nor Spotify is open";
pub const MUSIC_NOT_OPEN_ABOUT: &str = "Buddy can play, pause and skip only in these two.";
pub const MUSIC_SILENT: &str = "Nothing is playing";
pub const MUSIC_SILENT_ABOUT: &str = "Buddy sees only Music and Spotify, and no videos.";
pub const MUSIC_REFUSED_ABOUT: &str = "Allow it in System Settings, then ask again.";
pub const MUSIC_SEARCHED_ABOUT: &str = "Click the song there to play it.";
pub const WINDOW_CENTER: &str = "In the center";
pub const WINDOW_LEFT: &str = "On the left half";
pub const WINDOW_RIGHT: &str = "On the right half";
pub const WINDOW_TOP: &str = "On the top half";
pub const WINDOW_BOTTOM: &str = "On the bottom half";
pub const WINDOW_FULL: &str = "Fills the screen";
pub const WINDOW_CORNER: &str = "In the corner";
pub const WINDOW_NEXT_SCREEN: &str = "On the other screen";
pub const WINDOW_ONE_SCREEN: &str = "Buddy sees only one screen";
pub const WINDOW_RESIZED: &str = "New size";
pub const WINDOW_BIGGER: &str = "Bigger";
pub const WINDOW_SMALLER: &str = "Smaller";
pub const WINDOW_BACK: &str = "Back as it was";
pub const WINDOW_NONE: &str = "Buddy sees no window to move";
pub const WINDOW_NONE_ABOUT: &str =
    "Click the window first. One that fills a screen of its own can’t be moved.";
pub const ASKED_NOTHING: &str = "You asked nothing yet";
pub const ASKED_ALL: &str = "What you asked";

/// `what` is "about the landlord yesterday", or empty.
pub fn recall_title(count: u64, what: &str) -> String {
    let noun = match count {
        0 => "No dictation",
        1 => "Your dictation",
        _ => "Your dictations",
    };
    if what.is_empty() {
        noun.to_owned()
    } else {
        format!("{noun} {what}")
    }
}

/// What a click on one does, for VoiceOver.
pub fn recall_label(when: &str, words: &str) -> String {
    format!("Copy what you dictated, {when}: {words}")
}

pub fn battery_title(percent: u64) -> String {
    format!("Battery {percent}%")
}

/// macOS guesses it, so it is rounded to 5 minutes.
pub fn battery_time(minutes: u64, charging: bool) -> String {
    let minutes = minutes.div_ceil(5) * 5;
    let (hours, rest) = (minutes / 60, minutes % 60);
    let unit = if hours == 1 { "hour" } else { "hours" };
    let span = match (hours, rest) {
        (0, _) => format!("{rest} minutes"),
        (_, 0) => format!("{hours} {unit}"),
        _ => format!("{hours} {unit} {rest} minutes"),
    };
    if charging {
        format!("Charging. Full in about {span}.")
    } else {
        format!("About {span} left.")
    }
}

/// As the Finder counts: a gigabyte has 1,000,000,000 bytes.
pub fn storage_size(bytes: u64) -> String {
    let tenths = bytes / 100_000_000;
    if tenths >= 10_000 {
        format!("{}.{} TB", tenths / 10_000, tenths / 1000 % 10)
    } else if tenths >= 100 {
        format!("{} GB", tenths / 10)
    } else {
        format!("{}.{} GB", tenths / 10, tenths % 10)
    }
}
pub fn storage_free(size: &str) -> String {
    format!("{size} free")
}
pub fn storage_of(size: &str) -> String {
    format!("of {size} on this Mac")
}

pub fn volume_title(percent: u64) -> String {
    format!("Volume {percent}%")
}

/// `by` may be empty.
pub fn music_song(title: &str, by: &str) -> String {
    if by.is_empty() {
        title.to_owned()
    } else {
        format!("{title} · {by}")
    }
}
pub fn music_refused(app: &str) -> String {
    format!("Buddy may not control {app}")
}
pub fn music_failed(app: &str) -> String {
    format!("{app} didn’t do that")
}
pub fn music_searched(app: &str) -> String {
    format!("{app} has it in its search")
}
pub fn window_failed(app: &str) -> String {
    format!("{app} doesn’t let its window do that")
}
pub fn window_not_open(app: &str) -> String {
    format!("{app} isn’t open")
}
/// In points, as macOS counts.
pub fn window_size(app: &str, wide: u64, high: u64) -> String {
    format!("{app} · {wide} × {high}")
}
/// `number` of `count`, from 1.
pub fn asked_at(clock: &str, number: u64, count: u64) -> String {
    format!("Asked at {clock}. Number {number} of {count} in this talk.")
}
pub fn asked_only(count: u64) -> String {
    if count == 1 {
        "You asked only one thing".to_owned()
    } else {
        format!("You asked only {count} things")
    }
}
/// What Grok Bot is asked.
pub fn ask_latest(of: &str) -> String {
    format!("What’s the latest on {of}?")
}
pub fn ask_about(of: &str) -> String {
    format!("What can you tell me about {of}?")
}
pub fn ask_can_you_tell(rest: &str) -> String {
    format!("Can you tell me {rest}?")
}
pub fn ask_named_bot(name: &str, question: &str) -> String {
    format!("For my {name} bot: {question}")
}

/// A question without a service that may answer it.
pub const ASK_NO_SERVICE: &str = "Buddy can’t answer yet";
pub const ASK_NO_SERVICE_ABOUT: &str =
    "Turn on “Answer questions” on the Buddy page. Your question was not sent.";
pub fn ask_service(_service: &str) -> String {
    ASK_THINKING.to_owned()
}
/// "Nothing on" and one of the names of days above, or a date.
pub fn ask_nothing_on(days: &str) -> String {
    match days {
        ASK_THIS_WEEK | ASK_NEXT_WEEK | ASK_THIS_WEEKEND | ASK_NEXT_WEEKEND => {
            format!("Nothing {}", days.to_lowercase())
        }
        _ => format!("Nothing on {days}"),
    }
}

/// The button of a page that an answer cites, such as "example.com".
pub fn ask_open_source(host: &str) -> String {
    format!("Open {host} in your browser")
}

/// The same for a page that Gemini cites. Its address leads to Google, which sends the browser on.
pub fn ask_open_through_google(host: &str) -> String {
    format!("Open {host} in your browser, through Google")
}

pub fn ask_window_about(service: &str) -> String {
    format!(
        "When you ask about your screen, its text goes to {service} with the question. Never \
         passwords, codes or private windows."
    )
}

/// Before Buddy uses a tool of the user that may change something. What goes to the tool stands below.
pub const TOOL_ALLOW: &str = "Allow once";
/// Beside such a tool, where the user turns it on.
pub const TOOL_ASKS: &str = "Buddy asks you each time before he uses it.";
pub fn tool_ask(server: &str) -> String {
    format!("Can I use {server}?")
}
pub fn tool_ask_about(tool: &str, has_input: bool) -> String {
    if has_input {
        format!("“{tool}” may change something. It gets only this:")
    } else {
        format!("“{tool}” may change something. It gets no details.")
    }
}
/// After "yes": words do not count.
pub fn tool_click(server: &str) -> String {
    format!("Click “{TOOL_ALLOW}” to use {server}")
}
pub fn tool_working(server: &str) -> String {
    format!("Asking {server}…")
}

/// The cards that other apps on this Mac show through Buddy. Their name is what they say of themselves.
pub const SERVES_QUESTION: &str = "Question";
pub const SERVES_DECLINE: &str = "Don’t answer";
/// On the Buddy page, for Claude Code and Codex.
pub const SERVES_ON: &str = "Connected. Sessions that start from now on can use Buddy.";
pub const SERVES_WAITS: &str = "Connected. Buddy answers it once other apps may use him.";
pub const SERVES_TAKEN: &str = "Its settings have another server called “onset-buddy”. Rename or remove that one, then connect again.";
pub fn serves_from(name: &str) -> String {
    format!("From {name}")
}
/// The button of a card with a link, so that nobody has to guess where it leads.
pub fn serves_open(host: &str) -> String {
    format!("Open {host}")
}
/// After an answer that was spoken.
pub fn serves_told(name: &str) -> String {
    format!("Told {name}")
}
/// The user was still writing the answer.
pub fn serves_late(name: &str) -> String {
    format!("{name} stopped waiting")
}
pub fn serves_agent_about(name: &str) -> String {
    format!("Lets {name} show you a card and ask you through Buddy.")
}

/// The name of another assistant, such as "Claude Duet".
pub fn hand_over_paste(name: &str) -> String {
    format!("Paste it into {name}")
}

pub fn ask_too_slow(_service: &str) -> String {
    "Buddy took too long".to_owned()
}
pub fn ask_failed(_service: &str) -> String {
    "Buddy couldn’t answer".to_owned()
}
pub const ASK_OFFLINE: &str = "No connection";
pub fn ask_offline_about(_service: &str) -> String {
    "Buddy is offline. Reminders, screenshots and lists still work.".to_owned()
}
pub const ASK_TRY_AGAIN: &str = "Try again in a moment.";

/// Timers that Buddy keeps.
pub const ASK_TIMER: &str = "Timer";
pub const ASK_TIMER_WAKE: &str = "Wake up";
pub const ASK_TIMER_UP: &str = "time is up";
pub const ASK_TIMER_STOP: &str = "Stop timer";
pub const ASK_TIMER_STOPPED: &str = "Timer stopped";
pub const ASK_TIMERS_STOPPED: &str = "All timers stopped";
pub const ASK_TIMER_NONE: &str = "No timer is running";
pub const ASK_TIMER_WHICH: &str = "Which timer?";
pub const ASK_TIMER_EMPTY: &str = "For how long?";
pub const ASK_TIMER_EMPTY_ABOUT: &str = "Say “10 minutes” or “set a timer for 10 minutes”.";
pub const ASK_TIMER_TOO_LONG: &str = "A timer runs for 24 hours at most";
pub const ASK_TIMER_TOO_LONG_ABOUT: &str =
    "For later, say “remind me tomorrow at 9 to call the bank”.";
pub const ASK_TIMER_TOO_MANY: &str = "Too many timers are running";
pub const ASK_TIMER_TOO_MANY_ABOUT: &str = "Stop one first, or say “stop all timers”.";
pub const ASK_TIMER_SILENT: &str = "Sounds are off in Settings, so only the card will tell you.";

fn timer_some(count: u64, unit: &str) -> String {
    if count == 1 {
        format!("1 {unit}")
    } else {
        format!("{count} {unit}s")
    }
}

/// "10 minutes", "1 hour 30 minutes" or "1 minute 30 seconds".
pub fn timer_span(seconds: u64) -> String {
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let mut parts = Vec::new();
    if hours > 0 {
        parts.push(timer_some(hours, "hour"));
    }
    if minutes > 0 {
        parts.push(timer_some(minutes, "minute"));
    }
    if rest > 0 || seconds == 0 {
        parts.push(timer_some(rest, "second"));
    }
    parts.join(" ")
}

/// What stands behind the name of a new timer: "Pasta timer for 10 minutes".
pub fn timer_for(seconds: u64) -> String {
    format!("for {}", timer_span(seconds))
}

/// A timer without a name, when it is over.
pub fn timer_of(seconds: u64) -> String {
    format!("{ASK_TIMER} for {}", timer_span(seconds))
}

pub fn timer_left(seconds: u64) -> String {
    format!("{} left", timer_span(seconds))
}

/// The same in a row.
pub fn timer_left_short(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{} h {} min", seconds / 3600, seconds / 60 % 60)
    } else if seconds >= 60 {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} s")
    }
}

pub fn timer_ends(clock: &str) -> String {
    format!("Ends at {clock}.")
}

pub fn timer_ended(minutes: u64) -> String {
    format!("It ended {} ago.", timer_span(minutes * 60))
}

pub fn timers_running(count: u64) -> String {
    format!("{count} timers are running")
}

/// Under a new event, whose card says when it starts.
pub fn event_until(clock: &str) -> String {
    format!("Added to Calendar, until {clock}.")
}

/// What an event still needs, with words that would do.
pub fn event_say(words: &str, title: &str) -> String {
    format!("Say “{words}” to add “{title}”.")
}

pub fn app_none(name: &str) -> String {
    format!("No app is called “{name}”")
}

pub fn apps_several(name: &str) -> String {
    format!("Several apps fit “{name}”")
}

/// What stands behind the title of a new reminder: "Call the bank at 17:00 tomorrow".
pub fn ask_reminder_when(day: &AskDay, clock: Option<&str>) -> String {
    match (day, clock) {
        (AskDay::Today, Some(clock)) => agenda_at(clock, false),
        (AskDay::Tomorrow, Some(clock)) => agenda_at(clock, true),
        (AskDay::Other(day), Some(clock)) => format!("on {day} at {clock}"),
        (AskDay::Today, None) => "for today".to_owned(),
        (AskDay::Tomorrow, None) => "for tomorrow".to_owned(),
        (AskDay::Other(day), None) => format!("for {day}"),
    }
}

/// The day of a new reminder. `Other` is "Monday" or "January 5".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskDay {
    Today,
    Tomorrow,
    Other(String),
}

// A text of the user in other words

pub const REWRITE_REPLACE: &str = "Replace";
pub const REWRITE_ALLOW: &str = "Can I read what you select?";
pub const REWRITE_NOTHING: &str = "Select the text first";
pub const REWRITE_TOO_LONG: &str = "That is a lot of text";
pub const REWRITE_TOO_LONG_ABOUT: &str = "Select a page of it at most, then say it again.";
pub const REWRITE_PRIVATE: &str = "Buddy never reads this field or window";
pub const REWRITE_PRIVATE_ABOUT: &str =
    "Password fields, password managers and private windows stay yours alone.";
pub const REWRITE_CLICK: &str = "Click Replace to put it in, or Copy";
pub const REWRITE_SAME: &str = "Nothing to change";
pub const REWRITE_SAME_ABOUT: &str = "The text is fine as it is.";
pub const REWRITE_DONE: &str = "Text replaced";
pub const REWRITE_DONE_ABOUT: &str = "⌘Z in the app brings the old one back.";
pub const REWRITE_UNDO: &str = "Press ⌘Z in the app to get the old text back";
pub const REWRITE_MOVED: &str = "Something else is selected now";
pub const REWRITE_MOVED_ABOUT: &str =
    "Nothing was changed. Copy the new text and paste it where it belongs.";
pub const REWRITE_FAILED: &str = "The text did not go in";
pub const REWRITE_COPY_ABOUT: &str = "Copy it and paste it yourself.";

/// The same permission lets Buddy see the window, so it says so.
pub fn rewrite_allow_about(service: &str) -> String {
    format!(
        "It goes to {service} to be rewritten. Buddy may then also see the window when you ask. \
         Never passwords or codes."
    )
}

pub fn rewrite_nothing_about(words: &str) -> String {
    format!("Mark it in your app, then say “{words}” again.")
}

/// Under a new text that is too long for the card.
pub fn rewrite_more(characters: u64) -> String {
    format!("({characters} more characters)")
}

// Reminders that repeat, and those that are there

pub const ASK_REPEAT_UNCLEAR: &str = "Buddy repeats by day, week, month or year";
pub const ASK_REPEAT_UNCLEAR_ABOUT: &str =
    "Say “remind me every Monday at 9 to…”. Reminders itself can do more.";

/// "every day", "every other Monday", "every 3 weeks".
pub fn ask_every(each: u64, what: &str) -> String {
    match each {
        0 | 1 => format!("every {what}"),
        2 => format!("every other {what}"),
        _ => format!("every {each} {what}s"),
    }
}

/// Under a reminder that repeats: "every Monday".
pub fn ask_repeat_added(every: &str) -> String {
    format!("Added to Reminders, {every}.")
}

// Pulling things up on the Mac: files, apps that run, pages of System Settings, and several at once.
pub const FILE_OPENED: &str = "is open";
pub const FILE_SHOWN: &str = "is shown in the Finder";
pub const FILE_SHOWN_ABOUT: &str =
    "Buddy opens nothing that can run something or change your Mac. You can open it there.";
pub const FILE_IN_FINDER: &str = "Show in Finder";
pub const FILE_NONE: &str = "No such file found";
pub const FILE_NONE_ABOUT: &str = "Buddy looks in your own folders, by name, kind and date.";
pub const FOLDER_HOME: &str = "Home folder";
pub const FOLDER_ICLOUD: &str = "iCloud Drive";
pub const FOLDER_FAILED: &str = "The folder did not open";
pub const APPS_NONE_OPEN: &str = "No app is open";
pub const APP_IN_FRONT: &str = "In front";
pub const APP_IS_HIDDEN: &str = "Hidden";
pub const APP_ASKED_ABOUT: &str = "It is still open, and may ask you to save something.";
pub const APP_KEPT: &str = "Buddy doesn’t quit that one";
pub const OTHERS_HIDDEN: &str = "Everything else is hidden";
pub const OTHERS_NONE: &str = "There is nothing else to hide";
pub const WINDOW_MINIMIZED: &str = "The window is in the Dock";
pub const PANE_FAILED: &str = "System Settings did not open";
pub const PANE_SWITCH: &str = "Only you can switch that";
pub const PANE_SWITCH_ABOUT: &str = "macOS lets no app do it. The page is open in System Settings.";
pub const DISPLAY_FAILED: &str = "The screen did not go to sleep";
pub const STEPS_WORKING: &str = "Working on it…";
pub const STEPS_DONE: &str = "All done";
pub const STEPS_NONE: &str = "None of it worked";
pub const STEP_OPENED: &str = "Opened";
pub const STEP_LEFT: &str = "Left half";
pub const STEP_RIGHT: &str = "Right half";
pub const STEP_DONE: &str = "Done";
pub const STEP_NOT_DONE: &str = "Not done";
pub const STEP_TWO: &str = "Side by side works with two apps";
pub const STEP_ALONE: &str = "This needs a sentence of its own";

pub fn file_failed(name: &str) -> String {
    format!("“{name}” did not open")
}

pub fn file_none(name: &str) -> String {
    format!("No file is called “{name}”")
}

pub fn app_quit(name: &str) -> String {
    format!("{name} has quit")
}

pub fn app_asked(name: &str) -> String {
    format!("{name} was asked to quit")
}

pub fn app_hidden(name: &str) -> String {
    format!("{name} is hidden")
}

pub fn app_failed(name: &str) -> String {
    format!("{name} did not do that")
}

pub fn apps_open(count: u64) -> String {
    if count == 1 {
        "One app is open".into()
    } else {
        format!("{count} apps are open")
    }
}

pub fn steps_some(done: u64, all: u64) -> String {
    format!("{done} of {all} done")
}

pub const CHANGE_NONE_ABOUT: &str = "It has to be in Apple’s Reminders, and not done yet.";
pub const CHANGE_WHICH: &str = "Which one?";
pub const CHANGE_NO_DAY: &str = "No day";
pub const CHANGE_WHEN: &str = "When should it be due?";
pub const CHANGE_DONE: &str = "Marked as done in Reminders.";
pub const CHANGE_DONE_REPEATS: &str = "Done for this time. The next one stays in Reminders.";
pub const CHANGE_MOVED: &str = "Moved in Reminders.";
pub const CHANGE_UNDONE: &str = "Back as it was";
pub const CHANGE_FAILED: &str = "The reminder could not be changed";

pub fn change_none(name: &str) -> String {
    format!("No open reminder says “{name}”")
}

pub fn change_when_about(title: &str) -> String {
    format!("Say “tomorrow at 3” for “{title}”.")
}

pub const CHANGE_WHICH_ABOUT: &str = "Click it, or say “the first one”.";

// The brief of the day

pub const BRIEF_NO_CALENDAR: &str = "Your calendar is not connected.";
pub const BRIEF_COMING: &str = "Coming up";
pub const BRIEF_NO_WEATHER: &str =
    "Ask for the weather in your city once, and it is here every morning.";
pub const BRIEF_NO_REMINDERS: &str = "Your reminders are not connected.";

/// What the user has to go to first, where nobody knows how long the way is.
pub fn brief_first(place: &str, time: &str) -> String {
    format!("First stop: {place} at {time}.")
}

pub fn brief_leave_by(place: &str, time: &str) -> String {
    format!("Leave by {time} for {place}.")
}

pub fn brief_leave_now(place: &str) -> String {
    format!("Leave now for {place}.")
}

// What the services cost (docs/HELPER.md, What it costs).
pub const SPEND: &str = "AI spend";
pub const SPEND_TODAY: &str = "Today";
pub const SPEND_WEEK: &str = "This week";
pub const SPEND_ALL: &str = "All time";
pub const SPEND_MONEY: &str = "Spent";
pub const SPEND_TOKENS: &str = "Tokens";
pub const SPEND_REQUESTS: &str = "Requests";
pub const SPEND_SEARCHES: &str = "Web searches";
pub const SPEND_MODEL: &str = "Model";
pub const SPEND_IN_PLAN: &str = "In your plan";
pub const SPEND_FREE: &str = "Free";
pub const SPEND_UNKNOWN: &str = "No price";
pub const SPEND_NOTHING: &str = "Nothing counted yet";
pub const SPEND_NOTHING_ABOUT: &str =
    "From now on, Buddy counts every request to a service you connect. That uses no tokens.";
/// `when` is "today", "this week" or "since December 29".
pub fn spend_title(when: &str) -> String {
    if when.is_empty() {
        SPEND.to_owned()
    } else {
        format!("{SPEND} {when}")
    }
}
pub fn spend_since(day: &str) -> String {
    format!("Counted since {day}")
}
pub fn spend_in_out(input: &str, output: &str) -> String {
    format!("{input} in, {output} out")
}
pub fn spend_by(buddy: u64) -> String {
    format!("{buddy} from Buddy")
}
/// Requests whose price nobody said.
pub fn spend_not_priced(count: u64) -> String {
    let noun = if count == 1 { "request" } else { "requests" };
    format!("Without the price of {count} {noun}")
}
pub fn spend_planned(count: u64) -> String {
    format!("{count} in your ChatGPT plan")
}
pub const SPEND_LISTED: &str = "Estimated from list prices";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_said_the_way_people_say_them() {
        for (minute, short, long) in [
            (0, "0:00", "12:00 AM"),
            (430, "7:10", "7:10 AM"),
            (720, "12:00", "12:00 PM"),
            (1439, "23:59", "11:59 PM"),
        ] {
            assert_eq!(clock_time(minute, false), short);
            assert_eq!(clock_time(minute, true), long);
        }
        for (minutes, line) in [
            (0, "starts now"),
            (1, "in 1 minute"),
            (10, "in 10 minutes"),
            (60, "in 1 hour"),
            (80, "in 1 hour 20 minutes"),
            (149, "in 2 hours"),
            (239, "in 4 hours"),
        ] {
            assert_eq!(agenda_in(minutes), line);
        }
    }

    #[test]
    fn several_threads_are_counted_in_one_line() {
        for (counts, line) in [
            ((1, 0, 0, 0), "1 thread waits for you"),
            ((3, 0, 0, 0), "3 threads wait for you"),
            (
                (2, 1, 1, 0),
                "2 threads wait for you, 1 has failed, 1 has finished",
            ),
            ((0, 8, 0, 4), "8 threads have finished, 4 more"),
        ] {
            let (waiting, finished, failed, more) = counts;
            assert_eq!(helper_count(waiting, finished, failed, more), line);
        }
    }

    #[test]
    fn a_model_made_for_dictation_is_not_said_to_follow_instructions() {
        let about = models_rewriting_about(LanguageModels::ForDictation);
        assert!(about.contains("Installed.") && about.contains("need another model"));
        assert!(!about.contains("instructions"));
        assert!(language_model_needed(LanguageModels::ForDictation).is_some());
        assert_eq!(
            language_model_needed(LanguageModels::FollowInstructions),
            None
        );
    }

    #[test]
    fn write_only_my_voice_says_when_it_cannot_work() {
        let pauses = ModelCapabilities {
            word_timings: true,
            ..Default::default()
        };
        let cohere = Some(("Cohere", pauses));
        let (help, works) = own_voice_about(false, cohere, false);
        assert!(works && help.ends_with(OWN_VOICE_MODEL));
        assert_eq!(
            own_voice_about(true, cohere, false).0,
            "Everybody is written down until the download is done."
        );
        for on in [false, true] {
            assert_eq!(
                own_voice_about(on, cohere, true),
                (OWN_VOICE_ABOUT.to_owned(), true)
            );
            let parakeet = ModelCapabilities {
                streaming: true,
                ..pauses
            };
            let (help, works) = own_voice_about(on, Some(("Parakeet", parakeet)), true);
            assert!(!works && help.starts_with("Does not work with Parakeet."));
        }
        // Before a speech model is chosen nothing speaks against it.
        assert!(own_voice_about(false, None, false).1);
    }

    #[test]
    fn the_menu_says_what_a_dictation_here_becomes() {
        assert_eq!(
            mode_in_use(true, "Prompt", Some("Terminal")),
            "Prompt in Terminal"
        );
        assert_eq!(mode_in_use(true, "Clean", None), MODE_AUTO_ABOUT);
        assert_eq!(
            mode_in_use(false, "Casual", Some("Mail")),
            "Casual in every app"
        );
        assert_eq!(
            style_origin(Style::Prompt, "Terminals", false),
            "Auto picked Prompt for Terminals"
        );
        assert!(style_origin(Style::Prompt, "Terminals", true).starts_with("Not Prompt"));
    }

    #[test]
    fn every_built_in_app_style_names_apps_on_windows() {
        for rule in crate::AppStyles::default().rules() {
            assert!(style_examples_on_windows(&rule.id).is_some(), "{}", rule.id);
        }
    }

    #[test]
    fn history_says_how_a_rewrite_went() {
        for (outcome, here, service) in [
            (
                RewriteOutcome::Used,
                format!("Rewritten on {THIS_COMPUTER}"),
                "Rewritten by a connected service",
            ),
            (
                RewriteOutcome::PartlyUsed,
                format!("Partly rewritten on {THIS_COMPUTER}"),
                "Partly rewritten by a connected service",
            ),
            (
                RewriteOutcome::Refused("dropped_content".to_owned()),
                "Word rules only: the rewrite did not match your words".to_owned(),
                "Word rules only: the rewrite did not match your words",
            ),
        ] {
            let mut rewrite = Rewrite::here(outcome);
            assert_eq!(rewrite_label(&rewrite), here);
            rewrite.service = true;
            assert_eq!(rewrite_label(&rewrite), service);
        }
        assert_eq!(
            rewrite_label(&Rewrite::here(RewriteOutcome::NoModel)),
            "Word rules only: no language model for this mode"
        );
    }

    #[test]
    fn each_update_failure_names_the_step_that_failed() {
        let lines = [
            update_check_failed("offline"),
            update_download_failed("offline"),
            update_install_failed("offline"),
        ];
        assert_eq!(
            lines,
            [
                "Could not check: offline",
                "Could not download the update: offline",
                "Could not install the update: offline",
            ]
        );
        assert!(!UPDATE_REPLACE_BY_HAND.contains("Could not check"));
        assert!(UPDATE_REPLACE_BY_HAND.contains("cannot update itself"));
        assert!(UPDATE_REPLACE_BY_HAND.contains("Releases page"));
    }

    #[test]
    fn sizes_are_rounded_up_and_read_like_a_download_page() {
        for (bytes, expected) in [
            (0, "0 MB"),
            (1, "1 MB"),
            (527_797_280, "528 MB"),
            (999_000_001, "1.0 GB"),
            (1_117_320_736, "1.1 GB"),
        ] {
            assert_eq!(size_label(bytes), expected, "{bytes}");
        }
    }

    #[test]
    fn words_that_were_not_pasted_say_why_and_where_they_are() {
        use NotPastedReason::{DeliveryFailed, SecureField};
        let line = |reason, by, saved| not_pasted_line(reason, by, saved);
        assert_eq!(
            line(SecureField, Some("1Password"), true),
            "1Password is blocking typing. Your words are in History."
        );
        assert_eq!(
            line(SecureField, None, true),
            "Password field · Saved in History"
        );
        assert_eq!(
            line(DeliveryFailed, None, true),
            "Not pasted · Saved in History"
        );
        // Nothing is promised before the words are saved, or while History is off.
        for (reason, by) in [
            (SecureField, Some("1Password")),
            (SecureField, None),
            (DeliveryFailed, None),
        ] {
            assert!(!line(reason, by, false).contains("History"));
        }
        assert_eq!(
            not_pasted_reason(SecureField, Some("1Password")),
            "1Password was blocking typing"
        );
    }

    #[test]
    fn delivery_confirmations_and_history_labels_match_expected_copy() {
        assert_eq!(
            format_delivery_confirmation(true, Some("Notes"), None),
            "Added to Notes"
        );
        assert_eq!(
            format_delivery_confirmation(true, None, None),
            "Text inserted"
        );
        assert_eq!(
            format_delivery_confirmation(false, Some("Notes"), None),
            "Copied to clipboard"
        );
        assert_eq!(
            format_delivery_confirmation(true, Some("Terminal"), Some(Style::Prompt)),
            "Prompt · Added to Terminal"
        );
        assert_eq!(history_status_label(HistoryStatus::Delivered), None);
        assert_eq!(
            history_status_label(HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed)),
            Some("Not pasted")
        );
        assert_eq!(
            history_status_label(HistoryStatus::Cancelled),
            Some("Canceled")
        );
    }
}
