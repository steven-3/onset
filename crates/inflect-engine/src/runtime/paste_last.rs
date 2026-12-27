//! The shortcut that pastes the last dictation once more, where the cursor is now.
//!
//! It is no dictation: History, the numbers of the last dictation and what the engine learns from
//! edits stay as they are. The words come from History, so what was deleted there or has expired
//! is not pasted. Words History does not have, because it is off or could not be written, are
//! held in memory until the next dictation, and only while the shortcut is on. A dictation the
//! user cancelled does not count. Words that were kept from a password field do: the user asks
//! for them, as with Copy in the bar, and they go into no field that takes secret text.

use super::history::HistoryCmd;
use super::{EngineActor, EngineMsg, ObserverEvent};
use inflect_core::{
    AppContext, DeliveryOutcome, FrontApp, HistoryEntry, HistoryStatus, InflectError,
    NotPastedReason, SessionState, TextInjector, copy, needs_space_before,
};
use std::borrow::Cow;
use std::sync::mpsc;
use std::thread;

/// Presses that wait while the words of an earlier one go in. Key repeats never count.
const MOST_PRESSES: u8 = 5;

#[derive(Default)]
pub(super) struct PasteLast {
    /// Presses that are not done, the one being pasted among them.
    presses: u8,
    unsaved: Option<Words>,
}

/// The words of a dictation, and when it was made. They are the user's: never log them.
#[derive(Clone)]
struct Words {
    at: u64,
    text: String,
    saved: bool,
}

/// Why the words did not get into the app.
pub(crate) enum NotAgain {
    Nothing,
    Unreadable(InflectError),
    /// The field takes secret text, and who keeps typing private.
    SecretField {
        blocked_by: Option<String>,
        saved: bool,
    },
    Failed(InflectError),
}

impl PasteLast {
    /// Keeps the words of `entry` when History will not, and lets go of older ones.
    pub(super) fn remember(&mut self, entry: &HistoryEntry, keep: bool) {
        if !counts(entry)
            || self
                .unsaved
                .as_ref()
                .is_some_and(|u| u.at > entry.created_at)
        {
            return;
        }
        self.unsaved = keep.then(|| Words {
            at: entry.created_at,
            text: entry.final_text.clone(),
            saved: false,
        });
    }

    pub(super) fn forget(&mut self) {
        self.unsaved = None;
    }
}

/// Whether the shortcut may paste `entry`.
pub(super) fn counts(entry: &HistoryEntry) -> bool {
    entry.status != HistoryStatus::Cancelled && !entry.final_text.trim().is_empty()
}

impl EngineActor {
    /// Does nothing while a dictation is recorded or written: its words are on their way, and the
    /// ones before them are not what the user means.
    pub(super) fn paste_last_pressed(&mut self) {
        if self.settings.paste_last_shortcut().is_none() || self.session != SessionState::Idle {
            return;
        }
        self.paste_last.presses = (self.paste_last.presses + 1).min(MOST_PRESSES);
        if self.paste_last.presses == 1 {
            self.start_paste_last();
        }
    }

    fn start_paste_last(&mut self) {
        let (reply, saved) = mpsc::channel();
        self.history.send(HistoryCmd::ToPaste { reply });
        let unsaved = self.paste_last.unsaved.clone();
        let front_app = self.front_app.clone();
        let injector = self.injector.clone();
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-paste-last".to_owned())
            .spawn(move || {
                let saved = saved.recv().unwrap_or(Ok(None));
                let result = newest(unsaved, saved)
                    .and_then(|words| paste(&words, front_app.as_ref(), injector.as_ref()));
                let _ = tx.send(EngineMsg::PasteLastDone { result });
            });
        if spawned.is_err() {
            self.paste_last.presses = 0;
        }
    }

    pub(super) fn paste_last_done(&mut self, result: Result<(), NotAgain>) {
        match result {
            Ok(()) => {
                self.paste_last.presses = self.paste_last.presses.saturating_sub(1);
                // A dictation has started meanwhile.
                if self.session != SessionState::Idle {
                    self.paste_last.presses = 0;
                }
                if self.paste_last.presses > 0 {
                    self.start_paste_last();
                }
            }
            Err(why) => {
                self.paste_last.presses = 0;
                self.tell_not_pasted_again(why);
            }
        }
    }

    fn tell_not_pasted_again(&self, why: NotAgain) {
        let line = match why {
            NotAgain::Nothing => copy::PASTE_LAST_NOTHING.to_owned(),
            NotAgain::Unreadable(error) => {
                self.log_observer_error(&error);
                copy::HISTORY_UNREADABLE.to_owned()
            }
            // The line may name an app of the user, which is not for the log.
            NotAgain::SecretField { blocked_by, saved } => {
                let raw = InflectError::Deliver("refused delivery into secure text field".into());
                self.log_observer_error(&raw);
                copy::not_pasted_line(NotPastedReason::SecureField, blocked_by.as_deref(), saved)
            }
            NotAgain::Failed(error) => {
                self.emit_observer(ObserverEvent::Error(error));
                return;
            }
        };
        self.tell(ObserverEvent::Error(InflectError::Deliver(line)));
    }

    /// History could not save `entry`, or has saved it after all.
    pub(super) fn saved_for_paste_last(&mut self, entry: &HistoryEntry, saved: bool) {
        let keep = !saved && self.settings.paste_last.enabled;
        self.paste_last.remember(entry, keep);
    }
}

fn newest(
    unsaved: Option<Words>,
    saved: inflect_core::Result<Option<HistoryEntry>>,
) -> Result<Words, NotAgain> {
    let saved = match saved {
        Ok(entry) => entry.map(|entry| Words {
            at: entry.created_at,
            text: entry.final_text,
            saved: true,
        }),
        Err(error) if unsaved.is_none() => return Err(NotAgain::Unreadable(error)),
        Err(_) => None,
    };
    [saved, unsaved]
        .into_iter()
        .flatten()
        .max_by_key(|words| words.at)
        .ok_or(NotAgain::Nothing)
}

fn paste(
    words: &Words,
    front_app: &dyn FrontApp,
    injector: &dyn TextInjector,
) -> Result<(), NotAgain> {
    let refused = |field: Option<inflect_core::SecretField>| NotAgain::SecretField {
        blocked_by: field.and_then(|field| field.blocked_by),
        saved: words.saved,
    };
    let (app, before_cursor) = front_app
        .current_and_char_before_cursor()
        .unwrap_or_default();
    if let Some(app) = app.filter(|app| app.is_secure_field) {
        return Err(refused(AppContext::secret_field(&app)));
    }
    let text = if needs_space_before(before_cursor, &words.text) {
        Cow::Owned(format!(" {}", words.text))
    } else {
        Cow::Borrowed(words.text.as_str())
    };
    match injector.paste_and_put_back(&text) {
        Ok(DeliveryOutcome::Pasted) => Ok(()),
        Ok(DeliveryOutcome::RefusedSecureInput) => {
            Err(refused(front_app.secret_field().ok().flatten()))
        }
        Ok(DeliveryOutcome::CopiedToClipboard) => Err(NotAgain::Failed(InflectError::Deliver(
            copy::HISTORY_STATUS_NOT_PASTED.to_owned(),
        ))),
        Err(error) => Err(NotAgain::Failed(error)),
    }
}
