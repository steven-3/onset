//! The words of the window in front, for the dictation that goes into it.
//!
//! They are read on a thread of its own right after the key goes down, and used by whatever comes
//! after that: a dictation never waits for them. They live in the session and go with it. No log,
//! file, event or History entry has them, and no service is told of them.

use super::EngineActor;
use inflect_core::SessionId;
use inflect_text::{Nearby, go_on};
use std::borrow::Cow;
use std::thread;
use std::time::Duration;

/// How long a window may be read. The key is held for longer than that.
const READ_BUDGET: Duration = Duration::from_millis(400);

/// What was read around the cursor.
pub(crate) struct Around {
    words: Nearby,
    before_cursor: String,
    after_cursor: String,
}

impl Around {
    /// `text` as it goes into the sentence at the cursor. `now` is the character before the cursor
    /// at the paste: when it is another one than the one that was read, the cursor has moved, and
    /// the text stays as it is.
    pub(super) fn go_on<'a>(&self, text: &'a str, now: Option<char>) -> Cow<'a, str> {
        if now.is_none() || self.before_cursor.chars().next_back() != now {
            return Cow::Borrowed(text);
        }
        go_on(text, &self.before_cursor, &self.after_cursor)
    }
}

impl EngineActor {
    /// Reads the window in front for `session`, in the background.
    pub(super) fn read_screen(&self, session: SessionId) {
        // Words for the clipboard can go anywhere.
        if !self.settings.read_screen || !self.words_go_into_the_field() {
            return;
        }
        let Some(meta) = self.active_meta.as_ref().filter(|m| m.session == session) else {
            return;
        };
        let front_app = self.front_app.clone();
        let nearby = meta.nearby.clone();
        let field = meta.secure_field.clone();
        let cancelled = meta.cancel_flag.clone();
        let _ = thread::Builder::new()
            .name("inflect-screen".to_owned())
            .spawn(move || {
                let Some(screen) = front_app.screen_text(READ_BUDGET) else {
                    return;
                };
                if field.found() || cancelled.load(std::sync::atomic::Ordering::SeqCst) {
                    return;
                }
                let words = Nearby::new(Some(&screen), &[]);
                let _ = nearby.set(Around {
                    words,
                    before_cursor: screen.before_cursor,
                    after_cursor: screen.after_cursor,
                });
            });
    }

    /// `text` as heard, with the words of the screen where it has something that sounds like them.
    pub(super) fn with_words_nearby<'a>(&self, session: SessionId, text: &'a str) -> Cow<'a, str> {
        self.active_meta
            .as_ref()
            .filter(|m| m.session == session && !m.secure_field.found())
            .and_then(|m| m.nearby.get())
            .and_then(|around| {
                around
                    .words
                    .put_right(text, |word| self.vocab_matcher.reads(word))
            })
            .map_or(Cow::Borrowed(text), Cow::Owned)
    }
}
