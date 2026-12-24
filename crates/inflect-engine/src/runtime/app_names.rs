//! The names of the apps that run while somebody dictates, so that "T three code" said into
//! T3 Code is written "T3 Code". They are read at key down on a thread of their own, held for
//! that dictation only, and never logged or saved. Nothing waits for them: a dictation that ends
//! before they are read is written without them.

use super::EngineActor;
use inflect_core::SessionId;
use inflect_text::VocabMatcher;
use std::sync::{Arc, OnceLock};
use std::thread;

pub(super) type AppNames = Arc<OnceLock<Vec<String>>>;

impl EngineActor {
    pub(super) fn read_app_names(&self, session: SessionId) {
        let Some(meta) = self.active_meta.as_ref().filter(|m| m.session == session) else {
            return;
        };
        let names = meta.app_names.clone();
        let front_app = self.front_app.clone();
        let _ = thread::Builder::new()
            .name("inflect-app-names".to_owned())
            .spawn(move || {
                let _ = names.set(front_app.app_names());
            });
    }

    /// The user's vocabulary, with the apps `session` may name.
    pub(super) fn matcher_for(&self, session: SessionId) -> Arc<VocabMatcher> {
        self.active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .and_then(|m| m.app_names.get())
            .map_or_else(
                || self.vocab_matcher.clone(),
                |names| Arc::new(self.vocab_matcher.with_apps(names)),
            )
    }
}
