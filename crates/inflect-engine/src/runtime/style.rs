//! A dictation's style, chosen from the app its words go to (see `inflect_core::style`).
//!
//! The words go where the cursor is when they are pasted, so that app's style counts, not the
//! one of the app in which the key went down. The app is read at key down, when another app
//! comes to the front while the user speaks, at release, and at the paste. Whenever a look finds
//! an app with another style, the dictation goes on in that one. An app that cannot be read says
//! nothing, and the style stays as it was.

use super::field::SecureField;
use super::{EngineActor, ObserverEvent, StyleState, epoch_ms};
use crate::log::{LogEvent, StyleLogPayload};
use inflect_core::{
    AppContext, AppStyles, AppliedStyle, Mode, ModeKind, SessionEvent, SessionId, SessionState,
    Style, StyleChoice,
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
    field: Arc<SecureField>,
    /// Beside a rule's style, the selected mode's text, made by rules at release.
    pub(super) selected_text: Option<String>,
    /// The words may be written once more for another app.
    pub(super) may_write_again: bool,
}

impl StyleAtPaste {
    /// What speaks against the text as it was written, with `app` in front at the paste.
    pub(super) fn objection(&self, app: Option<&AppContext>) -> Option<SetAside> {
        if self.applied.is_some()
            && (self.field.found() || app.is_some_and(|app| app.is_secure_field))
        {
            return Some(SetAside::PasswordField);
        }
        let app = app.filter(|app| self.styles.can_choose_for(app) && !app.is_secure_field)?;
        let here = self.styles.style_for(&self.selected, Some(app));
        (style_of(&here) != style_of(&self.applied)).then_some(SetAside::OtherApp)
    }
}

fn style_of(applied: &Option<AppliedStyle>) -> Option<Style> {
    applied.as_ref().map(|applied| applied.style)
}

impl EngineActor {
    /// The answer of look number `look` at the app the words of `session` go to. Looks can
    /// overtake each other, and an older one says nothing new.
    pub(super) fn app_looked(&mut self, session: SessionId, look: u32, app: Option<AppContext>) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        if look < meta.look_read {
            return;
        }
        meta.look_read = look;
        if matches!(meta.style, StyleState::Looking { .. }) {
            self.choose_style(session, app);
        } else if !matches!(self.session, SessionState::Delivering { .. }) {
            // A text on its way out has a look of its own.
            self.follow_app(session, app);
        }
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
        // Over a password field the selected mode runs as it would with styles off.
        let applied = self
            .settings
            .app_styles
            .style_for(&meta.mode.kind, app.as_ref().filter(|a| !a.is_secure_field));
        self.write_in(session, applied, app);

        // A rewrite ahead started in no mode yet: nothing to cancel. Prime the decided mode
        // and rewrite the text decoded meanwhile in it.
        self.warm_local_llm_if_active();
        if let Some(text) = ahead {
            self.handle_pump_ahead_text(session, Some(text));
        }
    }

    /// Goes on in the style of `app` when that is another one than `session` has. Returns
    /// whether it was.
    fn follow_app(&mut self, session: SessionId, app: Option<AppContext>) -> bool {
        let styles = &self.settings.app_styles;
        let Some(meta) = self.active_meta.as_ref().filter(|m| m.session == session) else {
            return false;
        };
        let Some(app) = app.filter(|app| !app.is_secure_field && styles.can_choose_for(app)) else {
            return false;
        };
        // A password field switched the rules off for good.
        if !styles.enabled || meta.secure_field.found() {
            return false;
        }
        let applied = styles.style_for(&meta.selected.kind, Some(&app));
        let StyleState::Decided(before) = &meta.style else {
            return false;
        };
        if style_of(&applied) == style_of(before) {
            if applied != *before
                && let Some(meta) = self.active_meta.as_mut()
            {
                meta.style = StyleState::Decided(applied);
            }
            return false;
        }
        self.write_in(session, applied, Some(app));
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
    pub(super) fn other_app_at_paste(&mut self, session: SessionId, app: AppContext) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        if !matches!(self.session, SessionState::Delivering { .. }) {
            return;
        }
        meta.written_again = true;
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
        let styles = &self.settings.app_styles;
        let app = AppContext {
            bundle_id: Some(front.bundle_id.clone()),
            app_name: front.name.clone(),
            window_title: None,
            is_secure_field: false,
        };
        if !styles.enabled || !styles.can_choose_for(&app) {
            return None;
        }
        let selected = self.resolve_mode(&self.settings.mode);
        let style = styles.style_for(&selected.kind, Some(&app));
        Some(StyleChoice {
            app_name: Some(app.app_name),
            mode: style
                .as_ref()
                .map_or(selected.id, |applied| applied.style.mode_id()),
            style,
        })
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
                self.look_again(session);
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

    /// Whether a look has found a password field for `session` so far.
    pub(super) fn found_a_password_field(&self, session: SessionId) -> bool {
        self.field_of(session).is_some_and(|field| field.found())
    }

    /// What the paste of `session` checks. With app styles off, nothing.
    pub(super) fn style_at_paste(&self, session: SessionId) -> Option<StyleAtPaste> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session)?;
        let StyleState::Decided(applied) = &meta.style else {
            return None;
        };
        self.settings.app_styles.enabled.then(|| StyleAtPaste {
            styles: self.settings.app_styles.clone(),
            selected: meta.selected.kind.clone(),
            applied: applied.clone(),
            field: meta.secure_field.clone(),
            selected_text: meta.selected_text.clone(),
            may_write_again: !meta.written_again && meta.transcript.is_some(),
        })
    }
}
