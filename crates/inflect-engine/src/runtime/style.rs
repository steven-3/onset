//! A dictation's style, chosen from the app its words go to (see `inflect_core::style`).
//!
//! The words go where the cursor is when they are pasted, so that app's style counts, not the
//! one of the app in which the key went down. The app is read at key down, when another app
//! comes to the front while the user speaks, at release, and at the paste. Whenever a look finds
//! an app with another style, the dictation goes on in that one. An app that cannot be read says
//! nothing, and the style stays as it was.
//!
//! All of this is the mode Auto. A mode the user picked counts in every app, and no look changes
//! it (`EngineActor::follows_the_app`). In Professional the same looks also tell whether the words
//! go to a mail, which gets lines of its own; with Professional picked by hand they tell only that.

use super::field::{Moment, SecureField};
use super::{EngineActor, ObserverEvent, StyleState, epoch_ms};
use crate::log::{LogEvent, StyleLogPayload};
use inflect_core::{
    AppContext, AppStyles, AppliedStyle, CodePlace, Mode, ModeKind, ModePick, SessionEvent,
    SessionId, SessionState, Style, StyleChoice, is_mail,
};
use std::sync::Arc;

/// Why the paste did not send the text in the dictation's style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetAside {
    /// A look found a password field for the dictation: the selected mode's text goes out.
    PasswordField,
    /// The app in front changed once more after the words were written again for the one
    /// before. They go out as they are.
    OtherApp,
}

/// The app the shell last saw come to the front, before any dictation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AppInFront {
    pub(crate) bundle_id: String,
    pub(crate) name: String,
}

/// What the paste of a dictation checks first: that no password field was seen, and that the
/// app in front has the style the words were written in.
pub(super) struct StyleAtPaste {
    styles: AppStyles,
    selected: ModeKind,
    applied: Option<AppliedStyle>,
    /// The app and page `applied` was chosen for.
    looked_at: Option<AppContext>,
    /// Another app may still change the style.
    follows: bool,
    /// The mode they were written in.
    mode: Mode,
    /// The words were laid out as a mail, or as none. `None` in a mode that lays nothing out.
    mail_lines: Option<bool>,
    field: Arc<SecureField>,
    /// Beside a rule's style, the selected mode's text, made by rules at release.
    pub(super) selected_text: Option<String>,
    /// The words may be written once more for another app.
    pub(super) may_write_again: bool,
}

impl StyleAtPaste {
    /// What speaks against the text as it was written, with `app` in front at the paste.
    pub(super) fn objection(&self, app: Option<&AppContext>) -> Option<SetAside> {
        if self.field.found() || app.is_some_and(|app| app.is_secure_field) {
            return self.applied.is_some().then_some(SetAside::PasswordField);
        }
        let reads = self.follows || self.mail_lines.is_some();
        let app = app.filter(|app| reads && self.styles.can_choose_for(app))?;
        if is_same_page_untold(app, self.looked_at.as_ref()) {
            return None;
        }
        let other_style = self.follows
            && style_of(&self.styles.style_for(&self.selected, Some(app)))
                != style_of(&self.applied);
        let other_lines = self.may_write_again
            && (self.mail_lines.is_some_and(|mail| mail != is_mail(app))
                || !same_place(app, self.looked_at.as_ref(), &self.mode));
        (other_lines || other_style).then_some(SetAside::OtherApp)
    }
}

/// `app`, unless a password field has the focus in it.
fn known_app(app: Option<&AppContext>) -> Option<&AppContext> {
    app.filter(|app| !app.secret_field().is_some_and(|field| field.certain))
}

/// Whether as much of the code said out loud is written as code in `app` as where `looked_at` was
/// read.
fn same_place(app: &AppContext, looked_at: Option<&AppContext>, mode: &Mode) -> bool {
    CodePlace::of(Some(app), &mode.kind) == CodePlace::of(looked_at, &mode.kind)
}

fn lays_out_mail(mode: &Mode) -> bool {
    matches!(mode.kind, ModeKind::Professional)
}

/// Whether `app` is where `looked_at` was read, with an address the browser did not tell in full
/// this time: a look waits for it only for a moment.
fn is_same_page_untold(app: &AppContext, looked_at: Option<&AppContext>) -> bool {
    let Some(looked_at) = looked_at else {
        return false;
    };
    looked_at.bundle_id == app.bundle_id
        && looked_at.window_title == app.window_title
        && looked_at.page.as_ref().is_some_and(|then| {
            then.hosts.is_some() && app.page.as_ref().is_none_or(|now| now.may_be(then))
        })
}

fn style_of(applied: &Option<AppliedStyle>) -> Option<Style> {
    applied.as_ref().map(|applied| applied.style)
}

impl EngineActor {
    /// Whether the app the words of `session` go to decides its style: Auto was picked at key
    /// down and still is. Picking a mode while speaking leaves the dictation as it is by then.
    pub(super) fn follows_the_app(&self, session: SessionId) -> bool {
        self.active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && m.auto)
            && self.settings.picked() == ModePick::Auto
    }

    /// Whether the looks of `session` read the app: for its style, and in Professional to know
    /// whether the words go to a mail.
    pub(super) fn reads_the_app(&self, session: SessionId) -> bool {
        self.follows_the_app(session)
            || self
                .active_meta
                .as_ref()
                .is_some_and(|m| m.session == session && !m.auto && lays_out_mail(&m.selected))
    }

    /// The answer of look number `look` at the app the words of `session` go to. Looks can
    /// overtake each other, and an older one says nothing new. While the browser is asked again
    /// for its page, only a rule that already fits counts, and another answer follows.
    pub(super) fn app_looked(
        &mut self,
        session: SessionId,
        look: u64,
        app: Option<AppContext>,
        asking_again: bool,
    ) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        if look < meta.look_read {
            return;
        }
        meta.look_read = look;
        let looking = matches!(meta.style, StyleState::Looking { .. });
        let styles = &self.settings.app_styles;
        if asking_again
            && styles
                .style_for(&meta.selected.kind, app.as_ref())
                .is_none()
        {
            if looking {
                meta.looked_at = app;
            }
            return;
        }
        if looking {
            self.choose_style(session, app);
        } else if !matches!(self.session, SessionState::Delivering { .. }) {
            // A text on its way out has a look of its own.
            self.follow_app(session, app);
        }
    }

    /// Settles the style from what is known of the app by now, when the text is about to be
    /// written.
    pub(super) fn choose_style_now(&mut self, session: SessionId) {
        let meta = self.active_meta.as_mut().filter(|m| m.session == session);
        let app = meta.and_then(|meta| meta.looked_at.take());
        self.choose_style(session, app);
    }

    /// Settles the style of `session` from what the first look read of `app`, or from nothing
    /// when none answered in time.
    pub(super) fn choose_style(&mut self, session: SessionId, app: Option<AppContext>) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        let StyleState::Looking { ahead } =
            std::mem::replace(&mut meta.style, StyleState::Decided(None))
        else {
            return;
        };
        if meta.auto {
            // Over a password field the selected mode runs as it would with styles off. A field that
            // could not be told apart from one may still turn out ordinary: the check at release and
            // the one at the paste set the style aside when it does not.
            let applied = self
                .settings
                .app_styles
                .style_for(&meta.selected.kind, known_app(app.as_ref()));
            self.write_in(session, applied, app);
        } else {
            // Professional was picked: only whether this is a mail was open. Nothing chose a style.
            meta.to_mail = known_app(app.as_ref()).is_some_and(is_mail);
            meta.looked_at = app;
        }

        // A rewrite ahead started in no mode yet: nothing to cancel. Prime the decided mode
        // and rewrite the text decoded meanwhile in it.
        self.warm_local_llm_if_active();
        if let Some(text) = ahead {
            self.handle_pump_ahead_text(session, Some(text));
        }
    }

    /// Goes on in the style of `app`, and with the lines of a mail or without them, when that is
    /// another one than `session` has. Returns whether it was.
    fn follow_app(&mut self, session: SessionId, app: Option<AppContext>) -> bool {
        if !self.reads_the_app(session) {
            return false;
        }
        let styles = &self.settings.app_styles;
        let follows = self.follows_the_app(session);
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return false;
        };
        // While Onset cannot tell whether the field takes passwords, the app says nothing. The look
        // that finds an ordinary one speaks for it.
        let Some(app) = app.filter(|app| !app.is_secure_field && styles.can_choose_for(app)) else {
            return false;
        };
        // A password field switched the rules off for good.
        if meta.secure_field.is_password() || is_same_page_untold(&app, meta.looked_at.as_ref()) {
            return false;
        }
        let StyleState::Decided(before) = &meta.style else {
            return false;
        };
        let applied = if follows {
            styles.style_for(&meta.selected.kind, Some(&app))
        } else {
            before.clone()
        };
        let to_mail = is_mail(&app);
        // The same style in a terminal and in an editor, and yet a command is typed in one only.
        let same_lines = (to_mail == meta.to_mail || !lays_out_mail(&meta.mode))
            && same_place(&app, meta.looked_at.as_ref(), &meta.mode);
        if style_of(&applied) == style_of(before) && same_lines {
            meta.style = StyleState::Decided(applied);
            meta.to_mail = to_mail;
            meta.looked_at = Some(app);
            return false;
        }
        if follows {
            self.write_in(session, applied, Some(app));
        } else {
            meta.to_mail = to_mail;
            meta.looked_at = Some(app);
            meta.rewrite = None;
        }
        match &self.session {
            SessionState::Recording { .. } | SessionState::Transcribing { .. } => {
                self.cancel_rewriting();
                self.warm_local_llm_if_active();
                let heard = self.active_meta.as_ref().and_then(|m| m.heard.clone());
                self.handle_pump_ahead_text(session, heard);
            }
            SessionState::Polishing { transcript, .. } => {
                let transcript = transcript.clone();
                self.cancel_rewriting();
                self.apply_session_event(SessionEvent::WriteAgain {
                    session,
                    transcript,
                });
            }
            SessionState::Delivering { .. } | SessionState::Idle => {}
        }
        true
    }

    /// The paste found an app in front that has another style than the words were written in.
    /// Nothing was pasted. The words are written once more.
    pub(super) fn other_app_at_paste(&mut self, session: SessionId, look: u64, app: AppContext) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        if !matches!(self.session, SessionState::Delivering { .. }) {
            return;
        }
        meta.written_again = true;
        meta.look_read = meta.look_read.max(look);
        let Some(transcript) = meta.transcript.clone() else {
            return;
        };
        self.follow_app(session, Some(app));
        self.apply_session_event(SessionEvent::WriteAgain {
            session,
            transcript,
        });
    }

    /// Makes `applied`, or the selected mode without one, the style of `session`, and says so.
    fn write_in(
        &mut self,
        session: SessionId,
        applied: Option<AppliedStyle>,
        app: Option<AppContext>,
    ) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        meta.mode = match &applied {
            Some(applied) => applied.style.mode(),
            None => meta.selected.clone(),
        };
        meta.style = StyleState::Decided(applied.clone());
        meta.to_mail = known_app(app.as_ref()).is_some_and(is_mail);
        meta.looked_at = app.clone();
        meta.rewrite = None;
        meta.selected_text = None;
        let mode = meta.mode.id.clone();
        self.log
            .emit(LogEvent::DictationStyle(Box::new(StyleLogPayload {
                at_ms: epoch_ms(),
                session: session.0,
                style: applied.as_ref().map(|a| a.style),
                rule: applied.as_ref().map(|a| a.rule.clone()),
                mode: mode.to_string(),
                bundle_id: app.as_ref().and_then(|a| a.bundle_id.clone()),
            })));
        self.tell_style(
            session,
            StyleChoice {
                app_name: app.map(|a| a.app_name),
                style: applied,
                mode,
            },
        );
    }

    /// Tells the app about a style, unless it was told just that.
    fn tell_style(&mut self, session: SessionId, choice: StyleChoice) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        if meta.told.as_ref() != Some(&choice) {
            meta.told = Some(choice.clone());
            self.emit_observer(ObserverEvent::StyleChosen(choice));
        }
    }

    /// The style of the app the shell saw come to the front, when its id alone tells. A browser's
    /// page has to be read first.
    fn expected_style(&self) -> Option<StyleChoice> {
        let front = self.front.as_ref()?;
        let app = AppContext {
            bundle_id: Some(front.bundle_id.clone()),
            app_name: front.name.clone(),
            ..AppContext::default()
        };
        (self.settings.picked() == ModePick::Auto && self.settings.app_styles.can_choose_for(&app))
            .then(|| self.settings.auto_choice(Some(&app)))
    }

    /// At key down, before the app was read: the bar starts with the mode that is about to
    /// apply, and the look only confirms it.
    pub(super) fn tell_expected_style(&mut self, session: SessionId) {
        let looking = self
            .active_meta
            .as_ref()
            .is_some_and(|m| m.session == session && matches!(m.style, StyleState::Looking { .. }));
        if looking && let Some(choice) = self.expected_style() {
            self.tell_style(session, choice);
        }
    }

    /// The mode the next dictation will most likely be written in.
    pub(super) fn expected_mode(&self) -> Mode {
        self.expected_style()
            .and_then(|choice| choice.style)
            .map_or_else(
                || self.resolve_mode(&self.settings.mode),
                |applied| applied.style.mode(),
            )
    }

    /// Another app came to the front. While the user speaks, the words will go there. Between
    /// dictations its style says which model the next one needs.
    pub(super) fn app_came_to_front(&mut self, app: Option<AppInFront>) {
        if self.front == app {
            return;
        }
        self.front = app;
        match self.session {
            SessionState::Recording { session, .. } => {
                self.read_app_for_style(session, Moment::OtherApp);
            }
            SessionState::Idle => self.load_ahead(),
            _ => {}
        }
    }

    /// Sets the style a rule chose for `session` aside: the dictation goes on in the selected
    /// mode. Over a password field History records no style, as with styles off, and the
    /// selected mode's text made at release is returned, when there is one by then. A style the
    /// words were pasted in although the app has another one is marked so.
    pub(super) fn set_style_aside(
        &mut self,
        session: SessionId,
        reason: SetAside,
    ) -> Option<String> {
        let meta = self.active_meta.as_mut().filter(|m| m.session == session)?;
        let applied = meta.style.applied()?.clone();
        match reason {
            SetAside::PasswordField => {
                // The selected mode's text comes from the rules, with no rewrite asked for.
                meta.rewrite = None;
                meta.mode = meta.selected.clone();
                meta.style = StyleState::Decided(None);
                meta.to_mail = false;
                // The style is no longer the one of that app, should the doubt end.
                meta.looked_at = None;
                meta.selected_text.take()
            }
            SetAside::OtherApp => {
                meta.style = StyleState::Decided(Some(AppliedStyle {
                    app_changed: true,
                    ..applied
                }));
                None
            }
        }
    }

    /// Whether the looks so far make `session` go to a password field, with none under way that
    /// may still say otherwise.
    pub(super) fn found_a_password_field(&self, session: SessionId) -> bool {
        self.field_of(session)
            .is_some_and(|field| field.found_to_stay())
    }

    /// What the paste of `session` checks. In a mode the user picked, nothing, but for a mail in
    /// Professional.
    pub(super) fn style_at_paste(&self, session: SessionId) -> Option<StyleAtPaste> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session)?;
        let StyleState::Decided(applied) = &meta.style else {
            return None;
        };
        let follows = self.follows_the_app(session);
        (applied.is_some() || self.reads_the_app(session)).then(|| StyleAtPaste {
            styles: self.settings.app_styles.clone(),
            selected: meta.selected.kind.clone(),
            applied: applied.clone(),
            looked_at: meta.looked_at.clone(),
            follows,
            mode: meta.mode.clone(),
            mail_lines: lays_out_mail(&meta.mode).then_some(meta.to_mail),
            field: meta.secure_field.clone(),
            selected_text: meta.selected_text.clone(),
            may_write_again: !meta.written_again && meta.transcript.is_some(),
        })
    }
}
