//! What the mode Auto does in the app in front, for the menu that shows it (`Settings::auto_choice`).
//!
//! The menu reads the app and does not take what the shell said last (`Engine::app_in_front`): an
//! id says neither which page a browser shows nor that the cursor is in a password field, and
//! Windows says nothing.

use super::field::{ask_for_the_page, page_is_untold};
use super::{EngineActor, Reply};
use inflect_core::StyleChoice;
use std::thread;

impl EngineActor {
    /// Reads the app on a thread of its own, so that a key pressed meanwhile does not wait. A
    /// browser that does not tell its page at once is asked again, as at key down.
    pub(super) fn auto_here(&self, reply: Reply<StyleChoice>) {
        let front_app = self.front_app.clone();
        let settings = self.settings.clone();
        // Without a thread the caller gets no answer, and says nothing about the app.
        let _ = thread::Builder::new()
            .name("inflect-auto-here".to_owned())
            .spawn(move || {
                let app = front_app.current().ok().flatten().map(|app| {
                    if page_is_untold(&app) {
                        ask_for_the_page(front_app.as_ref(), app)
                    } else {
                        app
                    }
                });
                let _ = reply.send(settings.auto_choice(app.as_ref()));
            });
    }
}
