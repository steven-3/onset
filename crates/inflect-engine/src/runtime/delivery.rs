use super::field::Moment;
use super::history::{self, HistoryCmd};
use super::style::SetAside;
use super::{EngineActor, EngineMsg, ObserverEvent, elapsed_ms, epoch_ms, next_unique_id};
use crate::log::{DeliveredLogPayload, LogEvent};
use inflect_core::{
    AppContext, AppliedStyle, BuildInfo, DeliveryOutcome, DictationOutcome, FailureKind,
    FailureReason, HistoryEntry, HistoryId, HistoryStatus, InflectError, LastDelivery,
    LastDictation, Made, Mode, ModeKind, ModelId, NotPastedReason, PasteBehavior, PendingHistory,
    Result, Rewrite, SessionId, copy, needs_space_before,
};
use std::borrow::Cow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

/// The mode, speech model, target app and app style of a dictation, and how its rewrite went.
pub(super) struct SessionContext {
    pub(super) mode: Mode,
    pub(super) model: ModelId,
    pub(super) app: Option<AppContext>,
    pub(super) style: Option<AppliedStyle>,
    pub(super) rewrite: Option<Rewrite>,
    pub(super) made: Made,
}

impl EngineActor {
    pub(super) fn execute_deliver(&mut self, session: SessionId, text: String) {
        let paste = self.settings.paste;
        let front_app = self.front_app.clone();
        let injector = self.injector.clone();
        let home_root = self.home_root.clone();
        let local_root = self.local_root.clone();
        let cancel_flag = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.cancel_flag.clone())
            .unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let paste_claim = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session)
            .map(|m| m.paste.clone())
            .unwrap_or_default();
        let style = self.style_at_paste(session);
        let field = self.field_of(session).unwrap_or_default();
        let around = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == session && !matches!(m.mode.kind, ModeKind::Raw))
            .map(|m| m.nearby.clone());
        let tx = self.self_tx.clone();

        let _ = thread::Builder::new()
            .name("inflect-deliver".to_owned())
            .spawn(move || {
                if cancel_flag.load(Ordering::SeqCst) {
                    return;
                }
                let started = Instant::now();
                let look = field.begin(Moment::Paste);
                let number = look.number;
                let looked = if paste.paste_at_cursor {
                    // The field that gets the words: its answer is the last one.
                    let looked = front_app.current_and_char_before_cursor();
                    let found = looked
                        .as_ref()
                        .map(|(app, _)| app.as_ref().and_then(AppContext::secret_field))
                        .map_err(Clone::clone);
                    field.answer(look, &found);
                    looked
                } else {
                    front_app.current().map(|app| (app, None))
                };
                let (mut app, before_cursor) = looked.unwrap_or_default();
                let objection = style.as_ref().and_then(|s| s.objection(app.as_ref()));
                let (text, set_aside) = match (objection, style, &app) {
                    // The words go to an app they were not written for.
                    (Some(SetAside::OtherApp), Some(style), Some(app)) if style.may_write_again => {
                        let _ = tx.send(EngineMsg::OtherAppAtPaste {
                            session,
                            look: number,
                            app: app.clone(),
                        });
                        return;
                    }
                    (Some(SetAside::PasswordField), Some(style), _) => match style.selected_text {
                        Some(selected) => (selected, objection),
                        None => (text, None),
                    },
                    _ => (text, objection),
                };
                if paste.paste_at_cursor && app.as_ref().is_some_and(|ctx| ctx.is_secure_field) {
                    let raw = "refused delivery into secure text field";
                    let reason = FailureReason::new_with_homes(
                        FailureKind::Delivery,
                        raw,
                        &[home_root.as_path(), local_root.as_path()],
                    );
                    let _ = tx.send(EngineMsg::DeliverDone {
                        session,
                        result: Err((
                            NotPastedReason::SecureField,
                            InflectError::Deliver(raw.to_owned()),
                        )),
                        delivery: LastDelivery::Failed { reason },
                        pasted: None,
                        app,
                        set_aside,
                        fallback_error: None,
                        deliver_ms: elapsed_ms(started),
                        at_ms: epoch_ms(),
                    });
                    return;
                }
                if !paste_claim.begin_paste() {
                    return;
                }

                // Only the paste fits itself into the text around the cursor. History and a copy
                // keep the words as they are.
                let pasted = around.as_ref().and_then(|around| around.get()).map_or(
                    Cow::Borrowed(text.as_str()),
                    |around| {
                        let to = app.as_ref().map_or("", |app| app.app_name.as_str());
                        around.go_on(&text, before_cursor, to)
                    },
                );
                let pasted = if needs_space_before(before_cursor, &pasted) {
                    Cow::Owned(format!(" {pasted}"))
                } else {
                    pasted
                };
                let clipboard_only = PasteBehavior {
                    paste_at_cursor: false,
                    restore_clipboard: false,
                };
                let (result, delivery, fallback_error) = match injector.deliver(&pasted, &paste) {
                    Ok(DeliveryOutcome::Pasted) => (Ok(()), LastDelivery::Pasted, None),
                    // Found at the paste itself. The words stay out of the clipboard too.
                    Ok(DeliveryOutcome::RefusedSecureInput) => {
                        // The injector does not say why. The field still does.
                        if let (Some(app), Ok(Some(field))) =
                            (app.as_mut(), front_app.secret_field())
                        {
                            app.is_secure_field = true;
                            app.secret = Some(field);
                        }
                        let raw = "refused delivery into secure text field";
                        let reason = FailureReason::new_with_homes(
                            FailureKind::Delivery,
                            raw,
                            &[home_root.as_path(), local_root.as_path()],
                        );
                        (
                            Err((
                                NotPastedReason::SecureField,
                                InflectError::Deliver(raw.to_owned()),
                            )),
                            LastDelivery::Failed { reason },
                            None,
                        )
                    }
                    Ok(DeliveryOutcome::CopiedToClipboard) => {
                        if paste.paste_at_cursor {
                            // The words were on the clipboard for the paste, space and all. If
                            // the second copy fails, they still are.
                            if matches!(pasted, Cow::Owned(_)) {
                                let _ = injector.deliver(&text, &clipboard_only);
                            }
                            let raw = "paste unavailable; text left on clipboard";
                            let reason = FailureReason::new_with_homes(
                                FailureKind::Delivery,
                                raw,
                                &[home_root.as_path(), local_root.as_path()],
                            );
                            (
                                Ok(()),
                                LastDelivery::Clipboard {
                                    reason: Some(reason),
                                },
                                Some(InflectError::Deliver(raw.to_owned())),
                            )
                        } else {
                            (Ok(()), LastDelivery::Clipboard { reason: None }, None)
                        }
                    }
                    Err(err) if paste.paste_at_cursor => {
                        let reason = FailureReason::from_error_with_homes(
                            &err,
                            &[home_root.as_path(), local_root.as_path()],
                        );
                        match injector.deliver(&text, &clipboard_only) {
                            Ok(_) => (
                                Ok(()),
                                LastDelivery::Clipboard {
                                    reason: Some(reason),
                                },
                                Some(err),
                            ),
                            Err(_) => (
                                Err((NotPastedReason::DeliveryFailed, err)),
                                LastDelivery::Failed { reason },
                                None,
                            ),
                        }
                    }
                    Err(err) => {
                        let reason = FailureReason::from_error_with_homes(
                            &err,
                            &[home_root.as_path(), local_root.as_path()],
                        );
                        (
                            Err((NotPastedReason::DeliveryFailed, err)),
                            LastDelivery::Failed { reason },
                            None,
                        )
                    }
                };

                let _ = tx.send(EngineMsg::DeliverDone {
                    session,
                    result,
                    pasted: (delivery == LastDelivery::Pasted).then(|| pasted.into_owned()),
                    delivery,
                    app,
                    set_aside,
                    fallback_error,
                    deliver_ms: elapsed_ms(started),
                    at_ms: epoch_ms(),
                });
            });
    }

    /// What the user reads at once when the paste was refused, before History has the words.
    pub(super) fn refused(&self, session: SessionId) -> InflectError {
        let by = self.blocked_by(session);
        InflectError::Deliver(copy::not_pasted_line(
            NotPastedReason::SecureField,
            by.as_deref(),
            false,
        ))
    }

    fn blocked_by(&self, session: SessionId) -> Option<String> {
        let meta = self.active_meta.as_ref().filter(|m| m.session == session)?;
        meta.blocked_by.clone()
    }

    pub(super) fn execute_record_history(&mut self, pending: PendingHistory) {
        let now = epoch_ms();
        let SessionContext {
            mode,
            model,
            app,
            style,
            rewrite,
            made,
        } = self.session_context(pending.session);
        if pending.status == HistoryStatus::Delivered {
            self.record_dictation_delivered(&pending, now);
        }
        let sensitive = pending.status == HistoryStatus::NotPasted(NotPastedReason::SecureField)
            || self.dictation_met_a_secret_field(pending.session);

        let blocked_by = self.blocked_by(pending.session);

        self.keep_in_history(HistoryEntry {
            id: HistoryId::new(next_unique_id("hist")),
            created_at: now,
            raw_text: pending.raw_text,
            final_text: pending.final_text,
            mode: mode.id,
            model,
            app,
            audio_ms: pending.audio_ms,
            timings: pending.timings,
            status: pending.status,
            sensitive,
            blocked_by,
            style,
            rewrite,
            made: Some(made),
        });
    }

    /// What History records of `session` besides its words.
    pub(super) fn session_context(&self, session: SessionId) -> SessionContext {
        let made = self.made(session);
        match self.active_meta.as_ref().filter(|m| m.session == session) {
            Some(m) => SessionContext {
                mode: m.mode.clone(),
                model: m.model.clone(),
                app: m.app.clone(),
                style: m.style.applied().cloned(),
                rewrite: m.how_it_was_written(),
                made,
            },
            None => SessionContext {
                mode: self.resolve_mode(&self.settings.mode),
                model: self
                    .settings
                    .speech_model
                    .clone()
                    .unwrap_or_else(|| ModelId::new("unknown")),
                app: None,
                style: None,
                rewrite: None,
                made,
            },
        }
    }

    /// The version, the microphone and the language of `session`. The microphone is back with
    /// the engine once a recording has ended.
    pub(super) fn made(&self, session: SessionId) -> Made {
        Made {
            version: BuildInfo::current().stamp(),
            microphone: self.audio.as_ref().and_then(|audio| audio.microphone()),
            language: self
                .active_meta
                .as_ref()
                .filter(|m| m.session == session)
                .and_then(|m| m.transcript.as_ref()?.language.clone()),
        }
    }

    /// Hands `entry` to History's thread, which reports back when it is saved. A delivered
    /// dictation is reported at once, even when History is off, because the app confirms the
    /// paste with it.
    pub(super) fn keep_in_history(&mut self, entry: HistoryEntry) {
        if entry.status == HistoryStatus::Delivered {
            self.emit_observer(ObserverEvent::DictationFinished(entry.clone()));
        }
        let only_here = !self.settings.history.enabled && self.settings.paste_last.enabled;
        self.paste_last.remember(&entry, only_here);
        if self.settings.history.enabled {
            self.history.send(HistoryCmd::Save(Box::new(entry)));
        } else {
            self.tell_unsaved(entry);
        }
    }

    pub(super) fn history_saved(&mut self, entry: HistoryEntry, result: Result<bool>) {
        self.saved_for_paste_last(&entry, result.is_ok());
        if history::saved_event(&entry, &result) {
            self.emit_observer(ObserverEvent::DictationSaved(entry));
        } else if let Err(err) = result {
            self.emit_observer(ObserverEvent::Error(err));
            self.tell_unsaved(entry);
        }
    }

    /// Words that were not pasted and are not in History: the app has the last copy of them.
    fn tell_unsaved(&self, entry: HistoryEntry) {
        if matches!(entry.status, HistoryStatus::NotPasted(_)) {
            self.emit_observer(ObserverEvent::DictationUnsaved(entry));
        }
    }

    fn record_dictation_delivered(&mut self, pending: &PendingHistory, now: u64) {
        let delivery = self
            .active_meta
            .as_ref()
            .filter(|m| m.session == pending.session)
            .map_or(LastDelivery::None, |m| {
                m.last_delivery
                    .clone()
                    .unwrap_or(LastDelivery::Clipboard { reason: None })
            });
        let char_count = pending.final_text.chars().count().min(u32::MAX as usize) as u32;
        self.last_dictation = Some(LastDictation {
            at_ms: now,
            outcome: DictationOutcome::Completed,
            audio_ms: pending.audio_ms,
            stt_ms: pending.timings.stt_ms,
            polish_ms: pending.timings.polish_ms,
            deliver_ms: pending.timings.deliver_ms,
            release_to_insert_ms: pending.timings.release_to_insert_ms,
            char_count,
            delivery: delivery.clone(),
            error_reason: None,
        });
        self.log.emit(LogEvent::DictationDelivered(Box::new(
            DeliveredLogPayload {
                at_ms: now,
                session: pending.session.0,
                audio_ms: pending.audio_ms,
                stt_ms: pending.timings.stt_ms,
                polish_ms: pending.timings.polish_ms,
                deliver_ms: pending.timings.deliver_ms.unwrap_or(0),
                release_to_insert_ms: pending.timings.release_to_insert_ms,
                char_count,
                delivery,
            },
        )));
    }
}
