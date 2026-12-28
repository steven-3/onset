//! The records of `FfiHelperDesk.threads` and `.timers`. Only the engine in Blood lists, reads and answers threads
//! (blood/engine/helper/threads.blood). Here they are for the shell, which is the same for both, and the desk
//! in Rust has nothing to show.

use crate::FfiHelperDesk;
use crate::helper::FfiTalkOrder;
use crate::types::FfiHelperTimer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum FfiThreadState {
    Working,
    Waiting,
    Finished,
    Failed,
    Stopped,
    Idle,
}

/// "Runs", "12 min", "Login page", "Garden".
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadRow {
    pub id: String,
    /// Whose thread it is, by the id of its connection.
    pub source: String,
    pub title: String,
    pub place: String,
    pub state: FfiThreadState,
    pub what: String,
    pub span: String,
}

/// A message before it is sent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadDraft {
    /// For `sendDraft`. Another draft has another number.
    pub number: u64,
    /// The thread it goes to, for a link.
    pub id: String,
    pub title: String,
    pub place: String,
    /// What the thread asked, or empty for a message.
    pub question: String,
    /// The answers to pick from. A click puts one into the text.
    pub options: Vec<String>,
    /// The user may write something else.
    pub free: bool,
    pub text: String,
    /// Why it cannot go out as it is, or empty.
    pub problem: String,
    /// Why it did not go out and what to do, above everything else, or empty.
    pub note: String,
    /// The word on the button that opens the thread and comes first, or empty.
    pub open: String,
    pub send: String,
    pub cancel: String,
}

/// The sign-in that may write is missing. The button is for `allowWriting`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadAllow {
    pub server: String,
    pub button: String,
}

/// What a card about threads has beside its `FfiHelperAlert`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadCard {
    pub rows: Vec<FfiThreadRow>,
    /// A click on a row is for `pickThread`. Otherwise it opens the thread.
    pub picks: bool,
    /// Lines under the rows.
    pub notes: Vec<String>,
    pub draft: Option<FfiThreadDraft>,
    pub allow: Option<FfiThreadAllow>,
}

/// Whether Onset may write to the threads of a machine, for the settings.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadWriting {
    pub server: String,
    pub name: String,
    pub line: String,
    pub allowed: bool,
    /// The word on the button for `allowWriting`, or empty.
    pub button: String,
}

/// For `Engine.answer`, as `FfiTalkOrder.ask`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadQuestion {
    pub id: u64,
    pub system: String,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiThreadsView {
    pub card: Option<FfiThreadCard>,
    /// Empty while the switch is off.
    pub writing: Vec<FfiThreadWriting>,
    /// The waiting threads for `answerThread`, and the word on that button.
    pub answerable: Vec<String>,
    pub answer: String,
    /// To be asked once.
    pub ask: Option<FfiThreadQuestion>,
    /// The question that the card could not answer, for its field.
    pub again: String,
}

/// An app of this Mac: its name in the Finder, and its file without its ending.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiApp {
    pub name: String,
    pub file: String,
    pub path: String,
}

/// What the shell does for the timers, beside the card.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FfiTimersView {
    /// Play the sound once now.
    pub rings: bool,
    pub is_running: bool,
    pub keeps_awake: bool,
    /// Keep these in the settings.
    pub save: Option<Vec<FfiHelperTimer>>,
}

#[uniffi::export]
impl FfiHelperDesk {
    /// Bytes for the helper since the last call.
    pub fn outgoing(&self) -> Vec<u8> {
        Vec::new()
    }

    /// Call it after `view`.
    pub fn threads(&self, _now: u64) -> FfiThreadsView {
        FfiThreadsView {
            card: None,
            writing: Vec::new(),
            answerable: Vec::new(),
            answer: String::new(),
            ask: None,
            again: String::new(),
        }
    }

    pub fn pick_thread(&self, _id: String, _now: u64) -> bool {
        false
    }

    /// The user wants to type an answer to a thread that waits.
    pub fn answer_thread(&self, _id: String, _now: u64) -> bool {
        false
    }

    /// Only for a click on Send, with the text that stands on the card.
    pub fn send_draft(&self, _number: u64, _text: String, _now: u64) -> bool {
        false
    }

    pub fn cancel_draft(&self) {}

    /// What stands in the field of the draft with this number now.
    pub fn draft_written(&self, _number: u64, _text: String) {}

    /// The close button of the card.
    pub fn dismissed(&self, _now: u64) {
        self.opened();
    }

    pub fn held(&self, _pinned: bool, _words: bool) {}

    /// Call it after `view`. Only the desk in Blood keeps timers.
    pub fn timers(&self, _sounds: bool, _now: u64) -> FfiTimersView {
        FfiTimersView {
            rings: false,
            is_running: false,
            keeps_awake: false,
            save: None,
        }
    }

    pub fn restore_timers(&self, _timers: Vec<FfiHelperTimer>) {}

    pub fn stop_timer(&self, _id: u64, _now: u64) {}

    /// After `FfiTalkOrder::FindApp`, which only the desk in Blood gives.
    pub fn pick_app(&self, _apps: Vec<FfiApp>, _now: u64) -> FfiTalkOrder {
        FfiTalkOrder::Nothing
    }

    pub fn allow_writing(&self, _server: String) {}
}
