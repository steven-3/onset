//! What the mode Auto does in the app in front, for the menu that shows it (`Settings::auto_choice`).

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
                let mut app = front_app.current().ok().flatten();
                if let Some(app) = &mut app
                    && !app.is_secure_field
                    && app.page.as_ref().is_some_and(|page| page.hosts.is_none())
                {
                    app.page = front_app.web_page(app).or(app.page.take());
                }
                let _ = reply.send(settings.auto_choice(app.as_ref()));
            });
    }
}
