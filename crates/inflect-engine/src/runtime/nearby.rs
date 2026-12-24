//! The names a dictation may have: those of the window in front, of the apps that run, and the ones
//! Onset knows.
//!
//! They are read on a thread of its own right after the key goes down, and used by whatever comes
//! after that: a dictation never waits for them. They live in the session and go with it. No log,
//! file, event or History entry has them, and no service is told of them.

use super::EngineActor;
use super::field::SecureField;
use inflect_core::SessionId;
use inflect_text::{Nearby, VocabMatcher, go_on, names_to_hear, names_to_know};
use std::borrow::Cow;
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

/// How long a window may be read. The key is held for longer than that.
const READ_BUDGET: Duration = Duration::from_millis(400);

pub(super) type AppNames = Arc<OnceLock<Vec<String>>>;

/// The names that are likely in a dictation, and what was read around the cursor.
pub(crate) struct Around {
    pub(super) words: Nearby,
    /// The app it was read in.
    app: String,
    before_cursor: String,
    after_cursor: String,
}

impl Around {
    /// `text` as it goes into the sentence at the cursor. `now` is the character before the cursor
    /// at the paste: when it is another one than the one that was read, the cursor has moved, and
    /// the text stays as it is. So it does when the paste goes to another app than `app`.
    pub(super) fn go_on<'a>(&self, text: &'a str, now: Option<char>, app: &str) -> Cow<'a, str> {
        if app != self.app || now.is_none() || self.before_cursor.chars().next_back() != now {
            return Cow::Borrowed(text);
        }
        go_on(text, &self.before_cursor, &self.after_cursor)
    }
}

/// The taught words, and the names of a window that may still be read.
pub(super) struct NamesToCome {
    taught: Vec<String>,
    nearby: Arc<OnceLock<Around>>,
    field: Arc<SecureField>,
}

impl NamesToCome {
    /// What a recognizer listens for. `None` until the window was read and the field looked at,
    /// and for good over a field that takes secret text.
    pub(super) fn with_the_window(&self) -> Option<Vec<String>> {
        self.nearby
            .get()
            .filter(|_| !self.field.seen_now())
            .map(|around| names_to_hear(&self.taught, Some(&around.words)))
    }
}

impl EngineActor {
    /// Reads which apps run and what the window in front shows for `session`, in the background.
    pub(super) fn read_names(&self, session: SessionId) {
        let Some(meta) = self.active_meta.as_ref().filter(|m| m.session == session) else {
            return;
        };
        // Words for the clipboard can go anywhere.
        let may_read = self.settings.read_screen && self.words_go_into_the_field();
        let front_app = self.front_app.clone();
        let running = meta.app_names.clone();
        let nearby = meta.nearby.clone();
        let field = meta.secure_field.clone();
        let cancelled = meta.cancel_flag.clone();
        let _ = thread::Builder::new()
            .name("inflect-names".to_owned())
            .spawn(move || {
                let apps = front_app.app_names();
                let names = names_to_know(&apps);
                let _ = running.set(apps);
                let screen = may_read
                    .then(|| front_app.screen_text(READ_BUDGET))
                    .flatten()
                    .filter(|_| !field.found());
                if cancelled.load(Ordering::SeqCst) {
                    return;
                }
                let words = Nearby::new(screen.as_ref(), &names);
                let screen = screen.unwrap_or_default();
                let _ = nearby.set(Around {
                    words,
                    app: screen.app_name,
                    before_cursor: screen.before_cursor,
                    after_cursor: screen.after_cursor,
                });
            });
    }

    /// The names `session` may have, once they are read. None of a window over a field that takes
    /// secret text.
    pub(super) fn names_nearby(&self, session: SessionId) -> Option<&Nearby> {
        self.active_meta
            .as_ref()
            .filter(|m| m.session == session && !m.secure_field.found())
            .and_then(|m| m.nearby.get())
            .map(|around| &around.words)
    }

    /// What the recognizer listens for in `session`, for the thread that records it, which gets
    /// the names of the window as soon as they are read.
    pub(super) fn names_to_come(&self, session: SessionId) -> NamesToCome {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session);
        NamesToCome {
            taught: self.vocab_matcher.hints().to_vec(),
            nearby: meta.map(|m| m.nearby.clone()).unwrap_or_default(),
            field: meta.map(|m| m.secure_field.clone()).unwrap_or_default(),
        }
    }

    /// The user's vocabulary, with the apps `session` may name and the words its window shows.
    pub(super) fn matcher_for(&self, session: SessionId) -> Arc<VocabMatcher> {
        let apps = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .and_then(|m| m.app_names.get());
        let nearby = self.names_nearby(session);
        if apps.is_none() && nearby.is_none() {
            return self.vocab_matcher.clone();
        }
        let mut matcher = self
            .vocab_matcher
            .with_apps(apps.map_or(&[][..], Vec::as_slice));
        if let Some(nearby) = nearby {
            matcher = matcher.with_words_shown(nearby);
        }
        Arc::new(matcher)
    }
}
