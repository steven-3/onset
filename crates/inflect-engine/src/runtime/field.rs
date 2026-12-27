//! Whether a dictation goes to a field that takes secret text. The words of one reach no
//! language model, and the menu never shows them. On Auto and in Professional, the looks at key down, at release and
//! when another app comes to the front also read which app the words go to, for the style
//! (`style.rs`). They are the same looks, with the same numbers.
//!
//! While the words go into the focused field, the field is looked at when the key goes down,
//! before each rewrite while the key is held, at release beside the transcription, at a cancel,
//! and at the paste. Each look at key down, release and cancel runs on its own thread, so
//! nothing waits for it.
//!
//! Once a look finds a password field, the dictation counts as secret for good, wherever its
//! words are pasted in the end. A look that cannot tell (`SecretField::certain` off) counts as
//! secret until a later look finds an ordinary field: macOS keeps typing private for every app
//! at once, so a password manager in the background can make a chat box look like one.

use super::{EngineActor, EngineMsg, StyleState};
use crate::log::{LogEvent, LogSender, SecretFieldLogPayload};
use inflect_core::{AppContext, FrontApp, Result, SecretField, SessionId};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Instant;

#[derive(Default)]
pub(crate) struct SecureField {
    looks: Mutex<Looks>,
    looked: Condvar,
    log: LogSender,
    session: u64,
}

#[derive(Default)]
struct Looks {
    /// A look found a password field, or could not be made.
    secret: bool,
    /// The newest look that answered could not tell.
    unsure: bool,
    /// Looks are numbered as they start. A slow one does not overrule one that started later.
    started: u64,
    answered: u64,
    /// What the log has said last, so that it says it once.
    logged: Option<SecretField>,
    /// Looks on their own threads that have not ended.
    running: usize,
    release_look_started: bool,
    release_look_done: bool,
}

impl Looks {
    fn in_flight(&self) -> bool {
        self.running > 0 || (self.release_look_started && !self.release_look_done)
    }

    fn found(&self) -> bool {
        self.secret || self.unsure
    }
}

/// When a look is made. For the log.
#[derive(Clone, Copy)]
pub(super) enum Moment {
    KeyDown,
    /// Another app came to the front while the key was held.
    OtherApp,
    Rewrite,
    Release,
    Cancel,
    Paste,
}

impl Moment {
    const fn as_str(self) -> &'static str {
        match self {
            Self::KeyDown => "key_down",
            Self::OtherApp => "other_app",
            Self::Rewrite => "rewrite",
            Self::Release => "release",
            Self::Cancel => "cancel",
            Self::Paste => "paste",
        }
    }
}

/// A look that has started.
pub(super) struct Look {
    pub(super) number: u64,
    moment: Moment,
}

/// Whether the app in front is a browser that did not say which page it shows.
pub(super) fn page_is_untold(app: &AppContext) -> bool {
    !app.is_secure_field && app.page.as_ref().is_some_and(|page| page.hosts.is_none())
}

/// Asks the browser once more for its page, which can take half a second.
pub(super) fn ask_for_the_page(front_app: &dyn FrontApp, app: AppContext) -> AppContext {
    let page = front_app.web_page(&app).or_else(|| app.page.clone());
    AppContext { page, ..app }
}

impl SecureField {
    fn lock(&self) -> MutexGuard<'_, Looks> {
        self.looks.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(super) fn new(session: SessionId, log: LogSender) -> Self {
        Self {
            log,
            session: session.0,
            ..Self::default()
        }
    }

    /// Numbers a look that starts now.
    pub(super) fn begin(&self, moment: Moment) -> Look {
        let mut looks = self.lock();
        looks.started += 1;
        Look {
            number: looks.started,
            moment,
        }
    }

    /// Takes what `look` found. An error is no answer.
    pub(super) fn answer(&self, look: Look, found: &Result<Option<SecretField>>) {
        self.take(&mut self.lock(), look, found);
    }

    fn take(&self, looks: &mut Looks, look: Look, found: &Result<Option<SecretField>>) {
        let Ok(found) = found else {
            return;
        };
        looks.secret |= found.as_ref().is_some_and(|field| field.certain);
        if look.number > looks.answered {
            looks.answered = look.number;
            looks.unsure = found.as_ref().is_some_and(|field| !field.certain);
        }
        if looks.logged != *found {
            looks.logged.clone_from(found);
            self.log.emit(LogEvent::DictationSecretField(Box::new(
                SecretFieldLogPayload {
                    at_ms: super::epoch_ms(),
                    session: self.session,
                    moment: look.moment.as_str(),
                    field: found.clone(),
                },
            )));
        }
    }

    /// Looks at the focused field now. `true` when the words count as secret with that.
    pub(super) fn look(&self, front_app: &dyn FrontApp) -> bool {
        let look = self.begin(Moment::Rewrite);
        self.answer(look, &front_app.secret_field());
        self.found()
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
        looks.found()
    }

    /// Whether the looks that have ended make the words secret. Waits for nothing.
    pub(super) fn found(&self) -> bool {
        self.lock().found()
    }

    /// Whether a look found a password field, which no later look takes back.
    pub(super) fn is_password(&self) -> bool {
        self.lock().secret
    }

    /// The same as `found`, but not while a look runs that may still take a doubt back.
    pub(super) fn found_to_stay(&self) -> bool {
        let looks = self.lock();
        looks.secret || (looks.unsure && !looks.in_flight())
    }

    /// Whether the words count as secret, without waiting. A look still running counts as one
    /// that found a password field.
    pub(super) fn seen_now(&self) -> bool {
        let looks = self.lock();
        looks.found() || looks.in_flight()
    }

    /// Whether the words count as secret. Waits for the looks running until `deadline`; one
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
        looks.found()
    }

    /// Looks at the focused field on a thread of its own.
    fn look_in_background(self: &Arc<Self>, front_app: Arc<dyn FrontApp>, moment: Moment) {
        let look = self.begin(moment);
        self.lock().running += 1;
        let field = self.clone();
        let spawned = thread::Builder::new()
            .name("inflect-field-check".to_owned())
            .spawn(move || {
                let found = front_app.secret_field();
                let mut looks = field.lock();
                field.take(&mut looks, look, &found);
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

    /// Reads the app on a thread of its own and hands what it read to `found`, as `read_app` does.
    fn read_app_in_background(
        self: &Arc<Self>,
        front_app: Arc<dyn FrontApp>,
        counts: bool,
        moment: Moment,
        found: impl Fn(u64, Option<AppContext>, bool) + Send + 'static,
    ) -> bool {
        if counts {
            self.lock().running += 1;
        }
        let look = self.begin(moment);
        let field = self.clone();
        let spawned = thread::Builder::new()
            .name("inflect-app-check".to_owned())
            .spawn(move || {
                let ended = |looks: &mut Looks| looks.running -= 1;
                field.read_app(front_app.as_ref(), look, counts, ended, found);
            });
        if spawned.is_err() && counts {
            // Without a look, the words count as secret.
            let mut looks = self.lock();
            looks.secret = true;
            looks.running -= 1;
            self.looked.notify_all();
        }
        spawned.is_ok()
    }

    /// Reads the app and hands it to `found`, with the number of the look. When `counts`, the read
    /// is a look at the field too, and `ended` notes that it is over. A web page that was not told
    /// is asked for again: `found` then gets the app first and once more at the end, with its last
    /// argument saying that more is to come.
    fn read_app(
        &self,
        front_app: &dyn FrontApp,
        look: Look,
        counts: bool,
        ended: impl FnOnce(&mut Looks),
        found: impl Fn(u64, Option<AppContext>, bool),
    ) {
        let number = look.number;
        let read = front_app.current();
        if counts {
            let secret = read
                .as_ref()
                .map(|app| app.as_ref().and_then(AppContext::secret_field))
                .map_err(Clone::clone);
            let mut looks = self.lock();
            self.take(&mut looks, look, &secret);
            ended(&mut looks);
            self.looked.notify_all();
        }
        let app = read.ok().flatten();
        let untold = app.clone().filter(page_is_untold);
        found(number, app, untold.is_some());
        if let Some(app) = untold {
            found(number, Some(ask_for_the_page(front_app, app)), false);
        }
    }

    /// The look at release at the field alone.
    fn look_at_release(&self, front_app: &dyn FrontApp) {
        let look = self.begin(Moment::Release);
        let found = front_app.secret_field();
        let mut looks = self.lock();
        self.take(&mut looks, look, &found);
        looks.release_look_done = true;
        self.looked.notify_all();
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
    pub(super) fn look_at_field(&self, session: SessionId, moment: Moment) {
        if !self.words_go_into_the_field() {
            return;
        }
        if let Some(field) = self.field_of(session) {
            field.look_in_background(self.front_app.clone(), moment);
        }
    }

    /// The look at key down. For a mail or a style (`EngineActor::reads_the_app`) it reads the
    /// app once, for the field too, and reports with `AppLooked`. It reads the app even when the
    /// words go to the clipboard, where they are pasted by hand in that app; the field then does
    /// not count.
    pub(super) fn look_at_app(&mut self, session: SessionId) {
        let looking = self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && matches!(m.style, StyleState::Looking { .. }));
        if !looking {
            self.look_at_field(session, Moment::KeyDown);
            return;
        }
        if !self.read_app_for_style(session, Moment::KeyDown) {
            self.choose_style(session, None);
        }
    }

    /// Reads the app the words of `session` go to, for the style, on a thread of its own.
    /// Returns whether a look started.
    pub(super) fn read_app_for_style(&self, session: SessionId, moment: Moment) -> bool {
        if !self.reads_the_app(session) {
            return false;
        }
        let Some(field) = self.field_of(session) else {
            return false;
        };
        field.read_app_in_background(
            self.front_app.clone(),
            self.words_go_into_the_field(),
            moment,
            self.tells_the_app_of(session),
        )
    }

    /// Reports what a look read of the app with `AppLooked`.
    fn tells_the_app_of(
        &self,
        session: SessionId,
    ) -> impl Fn(u64, Option<AppContext>, bool) + Send + 'static {
        let tx = self.self_tx.clone();
        move |look, app, asking_again| {
            let _ = tx.send(EngineMsg::AppLooked {
                session,
                look,
                app,
                asking_again,
            });
        }
    }

    /// Whether the looks made the words of `session` secret. Waits for nothing.
    pub(super) fn dictation_met_a_secret_field(&self, session: SessionId) -> bool {
        self.field_of(session).is_some_and(|field| field.seen_now())
    }

    /// Starts the look at release on its own thread. It reads the app too where that counts: the
    /// words go where the cursor is now.
    pub(super) fn look_at_field_on_release(&self, session: SessionId) {
        if self.is_talk() || !self.words_go_into_the_field() {
            return;
        }
        let Some(field) = self.field_of(session) else {
            return;
        };
        if !field.claim_release_look() {
            return;
        }
        let front_app = self.front_app.clone();
        let tell = self
            .reads_the_app(session)
            .then(|| self.tells_the_app_of(session));
        let spawned = thread::Builder::new()
            .name("inflect-field-check".to_owned())
            .spawn({
                let field = field.clone();
                move || match tell {
                    Some(tell) => {
                        let look = field.begin(Moment::Release);
                        let ended = |looks: &mut Looks| looks.release_look_done = true;
                        field.read_app(front_app.as_ref(), look, true, ended, tell);
                    }
                    None => field.look_at_release(front_app.as_ref()),
                }
            });
        if spawned.is_err() {
            // Without a look, the words count as secret.
            field.lock().secret = true;
            field.lock().release_look_done = true;
        }
    }
}
