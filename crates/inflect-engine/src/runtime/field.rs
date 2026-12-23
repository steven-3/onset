//! Whether a dictation goes to a field that takes secret text. The words of one reach no
//! language model, and the menu never shows them. With app styles on, the look at key down
//! also reads which app the words go to, for the style.
//!
//! While the words go into the focused field, the field is looked at when the key goes down,
//! before each rewrite while the key is held, at release beside the transcription, at a cancel,
//! and at the paste. Each look at key down, release and cancel runs on its own thread, so
//! nothing waits for it. Once any look finds a secret field, the dictation counts as secret for
//! good, wherever its words are pasted in the end.

use super::{EngineActor, EngineMsg, StyleState};
use inflect_core::{AppContext, FrontApp, SessionId};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct SecureField {
    looks: Mutex<Looks>,
    looked: Condvar,
}

#[derive(Default)]
struct Looks {
    secret: bool,
    /// Looks on their own threads that have not ended.
    running: usize,
    release_look_started: bool,
    release_look_done: bool,
}

impl Looks {
    fn in_flight(&self) -> bool {
        self.running > 0 || (self.release_look_started && !self.release_look_done)
    }
}

impl SecureField {
    fn lock(&self) -> MutexGuard<'_, Looks> {
        self.looks.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Looks at the focused field now. `true` when this look or an earlier one found it secret.
    pub(super) fn look(&self, front_app: &dyn FrontApp) -> bool {
        let secret = front_app.is_secure_field().unwrap_or(false);
        let mut looks = self.lock();
        looks.secret |= secret;
        looks.secret
    }

    /// Whether the words may not go to a language model after release. Waits for the look at
    /// release until `deadline`. A look that has not ended by then counts as secret.
    pub(super) fn secret_at_release(&self, deadline: Instant) -> bool {
        let mut looks = self.lock();
        while !looks.release_look_done || looks.running > 0 {
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            looks = self
                .looked
                .wait_timeout(looks, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        looks.secret
    }

    /// Whether a look has found a secret field so far. Waits for nothing; a look still running
    /// does not count.
    pub(super) fn found(&self) -> bool {
        self.lock().secret
    }

    /// Whether a look found a secret field, without waiting. A look still running counts as
    /// one that found it.
    pub(super) fn seen_now(&self) -> bool {
        let looks = self.lock();
        looks.secret || looks.in_flight()
    }

    /// Whether a look found a secret field. Waits for the looks running until `deadline`; one
    /// that has not ended by then counts as one that found it.
    pub(super) fn seen_by(&self, deadline: Instant) -> bool {
        let mut looks = self.lock();
        while looks.in_flight() {
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            looks = self
                .looked
                .wait_timeout(looks, deadline - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        looks.secret
    }

    /// Looks at the focused field on a thread of its own.
    fn look_in_background(self: &Arc<Self>, front_app: Arc<dyn FrontApp>) {
        self.lock().running += 1;
        let field = self.clone();
        let spawned = thread::Builder::new()
            .name("inflect-field-check".to_owned())
            .spawn(move || {
                let secret = front_app.is_secure_field().unwrap_or(false);
                let mut looks = field.lock();
                looks.secret |= secret;
                looks.running -= 1;
                field.looked.notify_all();
            });
        if spawned.is_err() {
            // Without a look, the words count as secret.
            let mut looks = self.lock();
            looks.secret = true;
            looks.running -= 1;
            self.looked.notify_all();
        }
    }

    /// Reads the app on a thread of its own and hands what it read to `found`. When `field`
    /// counts, the read also looks at the field, as `look_in_background` does.
    fn read_app_in_background(
        self: &Arc<Self>,
        front_app: Arc<dyn FrontApp>,
        field: bool,
        found: impl FnOnce(Option<AppContext>) + Send + 'static,
    ) -> bool {
        if field {
            self.lock().running += 1;
        }
        let looks = self.clone();
        let spawned = thread::Builder::new()
            .name("inflect-app-check".to_owned())
            .spawn(move || {
                let app = front_app.current().ok().flatten();
                if field {
                    let mut state = looks.lock();
                    state.secret |= app.as_ref().is_some_and(|app| app.is_secure_field);
                    state.running -= 1;
                    looks.looked.notify_all();
                }
                found(app);
            });
        if spawned.is_err() && field {
            // Without a look, the words count as secret.
            let mut looks = self.lock();
            looks.secret = true;
            looks.running -= 1;
            self.looked.notify_all();
        }
        spawned.is_ok()
    }

    /// The look at release. With `app` it reads the app too, for the style.
    fn look_at_release(&self, front_app: &dyn FrontApp, app: bool) -> Option<AppContext> {
        let (secret, app) = if app {
            let app = front_app.current().ok().flatten();
            (app.as_ref().is_some_and(|app| app.is_secure_field), app)
        } else {
            (front_app.is_secure_field().unwrap_or(false), None)
        };
        let mut looks = self.lock();
        looks.secret |= secret;
        looks.release_look_done = true;
        self.looked.notify_all();
        app
    }

    /// Claims the look at release. `false` when it was already started.
    fn claim_release_look(&self) -> bool {
        !std::mem::replace(&mut self.lock().release_look_started, true)
    }
}

impl EngineActor {
    /// Whether the words will be pasted into the focused field. Words for the clipboard never
    /// reach it, so the field cannot make them secret.
    pub(super) fn words_go_into_the_field(&self) -> bool {
        self.settings.paste.paste_at_cursor
    }

    /// The secret-field looks of `session`, whatever its mode.
    pub(super) fn field_of(&self, session: SessionId) -> Option<Arc<SecureField>> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session)?;
        Some(meta.secure_field.clone())
    }

    /// Looks at the field on its own thread, as at key down and at a cancel.
    pub(super) fn look_at_field(&self, session: SessionId) {
        if !self.words_go_into_the_field() {
            return;
        }
        if let Some(field) = self.field_of(session) {
            field.look_in_background(self.front_app.clone());
        }
    }

    /// The look at key down. With app styles on it reads the app once, for the field and for the
    /// style, and reports with `AppLooked`. It reads the app even when the words go to the
    /// clipboard, where they are pasted by hand in that app; the field then does not count.
    pub(super) fn look_at_app(&mut self, session: SessionId) {
        let looking = self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && matches!(m.style, StyleState::Looking { .. }));
        if !looking {
            self.look_at_field(session);
            return;
        }
        if !self.look_again(session) {
            self.choose_style(session, None);
        }
    }

    /// Reads the app the words of `session` go to, for the style, on a thread of its own.
    /// Returns whether a look started.
    pub(super) fn look_again(&mut self, session: SessionId) -> bool {
        if !self.settings.app_styles.enabled {
            return false;
        }
        let Some(field) = self.field_of(session) else {
            return false;
        };
        let look = self.next_look();
        let tx = self.self_tx.clone();
        field.read_app_in_background(
            self.front_app.clone(),
            self.words_go_into_the_field(),
            move |app| {
                let _ = tx.send(EngineMsg::AppLooked { session, look, app });
            },
        )
    }

    /// Looks are numbered in the order they start, because a slow one can end after a later one.
    fn next_look(&mut self) -> u32 {
        self.active_meta.as_mut().map_or(0, |meta| {
            meta.looks += 1;
            meta.looks
        })
    }

    /// Whether any look found a secret field for `session`. Waits for nothing.
    pub(super) fn dictation_met_a_secret_field(&self, session: SessionId) -> bool {
        self.field_of(session).is_some_and(|field| field.seen_now())
    }

    /// Starts the look at release on its own thread. With app styles on it reads the app too:
    /// the words go where the cursor is now.
    pub(super) fn look_at_field_on_release(&mut self, session: SessionId) {
        if !self.words_go_into_the_field() {
            return;
        }
        let Some(field) = self.field_of(session) else {
            return;
        };
        if !field.claim_release_look() {
            return;
        }
        let front_app = self.front_app.clone();
        let styles = self.settings.app_styles.enabled;
        let look = self.next_look();
        let tx = self.self_tx.clone();
        let spawned = thread::Builder::new()
            .name("inflect-field-check".to_owned())
            .spawn({
                let field = field.clone();
                move || {
                    let app = field.look_at_release(front_app.as_ref(), styles);
                    if styles {
                        let _ = tx.send(EngineMsg::AppLooked { session, look, app });
                    }
                }
            });
        if spawned.is_err() {
            // Without a look, the words count as secret.
            field.lock().secret = true;
            field.lock().release_look_done = true;
        }
    }
}
