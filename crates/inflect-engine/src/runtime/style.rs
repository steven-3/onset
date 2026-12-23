//! A dictation's style, chosen from the app its words go to (see `inflect_core::style`).

use super::field::SecureField;
use super::{EngineActor, ObserverEvent, StyleState, epoch_ms};
use crate::log::{LogEvent, StyleLogPayload};
use inflect_core::{AppContext, AppStyles, AppliedStyle, ModeKind, SessionId, StyleChoice};
use std::sync::Arc;

/// Why a rule's style gave way to the selected mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SetAside {
    /// A look found a password field for the dictation.
    PasswordField,
    /// The app in front at the paste is not one the rule names, or it shows another page.
    OtherApp,
}

/// What the paste of a dictation in a rule's style checks first: that no password field was
/// seen, and that the rule still chooses the style for the app in front. Otherwise the selected
/// mode's text goes out instead.
pub(super) struct RuleAtPaste {
    /// The app and page the rule was chosen for.
    looked_at: Option<AppContext>,
    styles: AppStyles,
    selected: ModeKind,
    rule: String,
    field: Arc<SecureField>,
    /// The selected mode's text, made by rules at release.
    pub(super) selected_text: String,
}

impl RuleAtPaste {
    /// Why the rule's style gives way, with `app` in front at the paste, or `None` when it holds.
    /// An app that cannot be read is not the one the rule named.
    pub(super) fn set_aside(&self, app: Option<&AppContext>) -> Option<SetAside> {
        if self.field.found() || app.is_some_and(|app| app.is_secure_field) {
            return Some(SetAside::PasswordField);
        }
        let holds = self
            .styles
            .style_for(&self.selected, app)
            .is_some_and(|applied| applied.rule == self.rule)
            || app.is_some_and(|app| self.is_same_page_untold(app));
        (!holds).then_some(SetAside::OtherApp)
    }

    /// Whether `app` is where the rule was chosen, with an address the browser did not tell in
    /// full this time: a paste waits for it only for a moment.
    fn is_same_page_untold(&self, app: &AppContext) -> bool {
        let Some(looked_at) = &self.looked_at else {
            return false;
        };
        looked_at.bundle_id == app.bundle_id
            && looked_at.window_title == app.window_title
            && looked_at.page.as_ref().is_some_and(|then| {
                then.hosts.is_some() && app.page.as_ref().is_none_or(|now| now.may_be(then))
            })
    }
}

impl EngineActor {
    /// Takes what the look at key down read. While the browser is asked again for its page, only
    /// a rule that already fits settles the style, and otherwise `choose_style_now` may.
    pub(super) fn app_looked(
        &mut self,
        session: SessionId,
        app: Option<AppContext>,
        asking_again: bool,
    ) {
        if asking_again {
            let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
                return;
            };
            let styles = &self.settings.app_styles;
            if styles.style_for(&meta.mode.kind, app.as_ref()).is_none() {
                meta.looked_at = app;
                return;
            }
        }
        self.choose_style(session, app);
    }

    /// Settles the style from what is known of the app by now, when the text is about to be
    /// written.
    pub(super) fn choose_style_now(&mut self, session: SessionId) {
        let meta = self.active_meta.as_mut().filter(|m| m.session == session);
        let app = meta.and_then(|meta| meta.looked_at.take());
        self.choose_style(session, app);
    }

    /// Settles the style of `session` from what the look at key down read of `app`, or from
    /// nothing when the look did not answer in time. Runs once per dictation: a later call
    /// finds the style decided and does nothing.
    pub(super) fn choose_style(&mut self, session: SessionId, app: Option<AppContext>) {
        let Some(meta) = self.active_meta.as_mut().filter(|m| m.session == session) else {
            return;
        };
        let StyleState::Looking { ahead } =
            std::mem::replace(&mut meta.style, StyleState::Decided(None))
        else {
            return;
        };
        // Over a password field the selected mode runs as it would with styles off. A field that
        // could not be told apart from one may still turn out ordinary: the check at release and
        // the one at the paste set the style aside when it does not.
        let known = app
            .as_ref()
            .filter(|app| !app.secret_field().is_some_and(|field| field.certain));
        let applied = self.settings.app_styles.style_for(&meta.mode.kind, known);
        if let Some(applied) = &applied {
            meta.mode = applied.style.mode();
        }
        meta.style = StyleState::Decided(applied.clone());
        meta.looked_at = app.clone();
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
        self.emit_observer(ObserverEvent::StyleChosen(StyleChoice {
            app_name: app.map(|a| a.app_name),
            style: applied,
            mode,
        }));

        // A rewrite ahead started in no mode yet: nothing to cancel. Prime the decided mode
        // and rewrite the text decoded meanwhile in it.
        self.warm_local_llm_if_active();
        if let Some(text) = ahead {
            self.handle_pump_ahead_text(session, Some(text));
        }
    }

    /// Sets the style a rule chose for `session` aside: the dictation goes on in the selected
    /// mode. Over a password field History records no style, as with styles off; for another
    /// app it records the rule's style as set aside. Returns the selected mode's text made at
    /// release, when there is one by then.
    pub(super) fn set_style_aside(
        &mut self,
        session: SessionId,
        reason: SetAside,
    ) -> Option<String> {
        let meta = self.active_meta.as_mut().filter(|m| m.session == session)?;
        let applied = meta.style.applied()?.clone();
        // The selected mode's text comes from the rules, with no rewrite asked for.
        meta.rewrite = None;
        meta.mode = meta.selected.clone();
        meta.style = StyleState::Decided(match reason {
            SetAside::PasswordField => None,
            SetAside::OtherApp => Some(AppliedStyle {
                app_changed: true,
                ..applied
            }),
        });
        meta.selected_text.take()
    }

    /// Whether the looks so far make `session` go to a password field, with none under way that
    /// may still say otherwise.
    pub(super) fn found_a_password_field(&self, session: SessionId) -> bool {
        self.field_of(session)
            .is_some_and(|field| field.found_to_stay())
    }

    /// What the paste of `session` checks, when a rule chose its style.
    pub(super) fn rule_at_paste(&self, session: SessionId) -> Option<RuleAtPaste> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session)?;
        let applied = meta.style.applied()?;
        Some(RuleAtPaste {
            looked_at: meta.looked_at.clone(),
            styles: self.settings.app_styles.clone(),
            selected: meta.selected.kind.clone(),
            rule: applied.rule.clone(),
            field: meta.secure_field.clone(),
            selected_text: meta.selected_text.clone()?,
        })
    }
}
