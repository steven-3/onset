//! Shared user-facing copy displayed by multiple platform shells (macOS, Windows, and future
//! shells). Platform-specific phrasing stays in each shell; identical cross-platform labels,
//! mode descriptions, status words, and delivery confirmations live here.

use crate::history::HistoryStatus;
use crate::mode::ModeKind;
use crate::style::Style;

pub const STATUS_READY: &str = "Ready";
pub const STATUS_PAUSED: &str = "Paused";
pub const STATUS_LISTENING: &str = "Listening";
pub const STATUS_LISTENING_ELLIPSIS: &str = "Listening…";
pub const STATUS_TRANSCRIBING: &str = "Transcribing…";
pub const STATUS_REWRITING: &str = "Rewriting…";
pub const STATUS_INSERTING: &str = "Inserting…";
pub const STATUS_COPYING: &str = "Copying…";
pub const STATUS_NO_SPEECH_MODEL: &str = "No speech model";
pub const STATUS_NO_SPEECH_MODEL_SELECTED: &str = "No speech model selected";

pub const CONFIRM_TEXT_INSERTED: &str = "Text inserted";
pub const CONFIRM_COPIED_TO_CLIPBOARD: &str = "Copied to clipboard";

pub const HISTORY_STATUS_NOT_PASTED: &str = "Not pasted";
pub const HISTORY_STATUS_CANCELLED: &str = "Cancelled";
pub const HISTORY_OFF: &str = "History is off";
pub const HISTORY_EMPTY_PASTE: &str = "Your first dictation will appear here.";
pub const HISTORY_EMPTY_COPY: &str = "Dictations will be copied to the clipboard.";

// Why the microphone cannot be used. The recording bar shows only the first sentence.
pub const MIC_NONE: &str = "No microphone found. Connect one, then try again.";
pub const MIC_CHOSEN_GONE: &str =
    "The chosen microphone is not connected. Connect it, or choose another one in Settings.";
pub const MIC_DISCONNECTED: &str = "The microphone was disconnected. Connect it, then try again.";
pub const MIC_CHANGED: &str = "The microphone's settings changed. Try again.";
pub const MIC_BUSY: &str = "Another app is using the microphone. Close that app, then try again.";
pub const MIC_FAILED: &str = "Could not open the microphone";

pub const UPDATE_CHECK: &str = "Check for updates";
pub const UPDATE_CHECKING: &str = "Checking for updates…";
pub const UPDATE_UP_TO_DATE: &str = "Up to date.";
pub const UPDATE_READY: &str = "Update ready";
pub const UPDATE_RESTART: &str = "Restart to update";
pub const UPDATE_NEWER_FORMAT: &str =
    "This update uses a newer format. Download it from GitHub Releases.";
pub const UPDATE_OPEN_RELEASES: &str = "Open Releases";

pub fn update_downloading(version: &str) -> String {
    format!("Downloading {version}…")
}

pub fn update_ready(version: &str) -> String {
    format!("{UPDATE_READY}: {version}")
}

pub fn update_installing(version: &str) -> String {
    format!("Installing {version}…")
}

pub fn update_check_failed(reason: &str) -> String {
    format!("Could not check: {reason}")
}

/// One-line description for each mode kind, shown in mode lists and pickers.
pub fn mode_summary(kind: &ModeKind) -> &str {
    match kind {
        ModeKind::Raw => "Keeps fillers and false starts.",
        ModeKind::Clean => "Removes fillers and false starts.",
        ModeKind::Professional => "Corrects grammar and punctuation.",
        ModeKind::Casual => "Reads like a text message.",
        ModeKind::Prompt => "Turns speech into a direct request for an AI assistant.",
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
            Some(name) => format!("Inserted in {name}"),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::NotPastedReason;

    #[test]
    fn mode_descriptions_and_examples_cover_every_built_in_kind() {
        for kind in [
            ModeKind::Raw,
            ModeKind::Clean,
            ModeKind::Professional,
            ModeKind::Casual,
            ModeKind::Prompt,
        ] {
            assert!(!mode_summary(&kind).is_empty());
            assert!(mode_example(&kind).is_some());
        }
        let custom = ModeKind::Custom {
            instructions: "Be concise.".to_owned(),
        };
        assert_eq!(mode_summary(&custom), "Be concise.");
        assert_eq!(mode_example(&custom), None);
    }

    #[test]
    fn delivery_confirmations_and_history_labels_match_expected_copy() {
        assert_eq!(
            format_delivery_confirmation(true, Some("Notes"), None),
            "Inserted in Notes"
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
            "Prompt · Inserted in Terminal"
        );
        assert_eq!(history_status_label(HistoryStatus::Delivered), None);
        assert_eq!(
            history_status_label(HistoryStatus::NotPasted(NotPastedReason::DeliveryFailed)),
            Some("Not pasted")
        );
        assert_eq!(
            history_status_label(HistoryStatus::Cancelled),
            Some("Cancelled")
        );
    }
}
