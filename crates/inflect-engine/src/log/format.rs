use super::{HeardLogPayload, LogEvent, ModelLoadKind};
use inflect_core::{CancelReason, DictationOutcome, FailureReason, RecordingTrigger, Style};
use std::fmt::Write as _;

pub fn format_log_event(event: &LogEvent, out: &mut String) {
    match event {
        LogEvent::Readiness {
            at_ms,
            trigger,
            readiness,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=readiness trigger={trigger} microphone={} accessibility_trusted={} listen_event_access={} post_event_access={} secure_keyboard_input={}",
                readiness.microphone.as_str(),
                readiness.accessibility_trusted,
                readiness.listen_event_access,
                readiness.post_event_access,
                readiness.secure_keyboard_input,
            );
        }
        LogEvent::HotkeyTapCreated(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=hotkey.tap_created tap_kind={} binding=",
                payload.tap_kind.as_str()
            );
            write_quoted(out, &payload.binding);
        }
        LogEvent::HotkeyTapFailed(payload) => {
            write_ts(out, payload.at_ms);
            out.push_str(" event=hotkey.tap_failed");
            write_failure_reason(out, &payload.reason);
        }
        LogEvent::HotkeyTapStopped { at_ms } => {
            write_ts(out, *at_ms);
            out.push_str(" event=hotkey.tap_stopped");
        }
        LogEvent::HotkeyFirstEvent {
            at_ms,
            tap_kind,
            timestamp_unit,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=hotkey.first_event tap_kind={} timestamp_unit={}",
                tap_kind.as_str(),
                timestamp_unit.as_str(),
            );
        }
        LogEvent::HotkeyReenabled {
            at_ms,
            tap_reenable_count,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=hotkey.reenabled tap_reenable_count={tap_reenable_count}"
            );
        }
        LogEvent::HotkeyAction { at_ms, action } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event={} action={}",
                action.event_name(),
                action.as_str()
            );
        }
        LogEvent::HotkeyArmTransition(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=hotkey.arm_state state={}",
                payload.state.as_str()
            );
            if let Some(reason) = &payload.reason {
                write_failure_reason(out, reason);
            }
        }
        LogEvent::Update(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(out, " event=update step={}", payload.step.as_str());
            if let Some(version) = &payload.version {
                out.push_str(" version=");
                write_token_or_quoted(out, version);
            }
            if let Some(reason) = &payload.reason {
                write_failure_reason(out, reason);
            }
        }
        LogEvent::DictationStarted {
            at_ms,
            session,
            trigger,
        } => {
            write_ts(out, *at_ms);
            let trigger_str = match trigger {
                RecordingTrigger::Hold => "hold",
                RecordingTrigger::HandsFree => "hands_free",
            };
            let _ = write!(
                out,
                " event=dictation.started session={session} trigger={trigger_str}"
            );
        }
        LogEvent::DictationFirstAudio {
            at_ms,
            session,
            key_down_to_first_sample_ms,
        } => {
            write_ts(out, *at_ms);
            match key_down_to_first_sample_ms {
                Some(ms) => {
                    let _ = write!(
                        out,
                        " event=dictation.first_audio session={session} key_down_to_first_sample_ms={ms}"
                    );
                }
                None => {
                    let _ = write!(
                        out,
                        " event=dictation.first_audio session={session} key_down_to_first_sample_ms=invalid"
                    );
                }
            }
        }
        LogEvent::DictationReleased { at_ms, session } => {
            write_ts(out, *at_ms);
            let _ = write!(out, " event=dictation.released session={session}");
        }
        LogEvent::DictationTranscribed {
            at_ms,
            session,
            audio_ms,
            stt_ms,
            char_count,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=dictation.transcribed session={session} audio_ms={audio_ms} stt_ms={stt_ms} char_count={char_count}"
            );
        }
        LogEvent::DictationHeard(payload) => {
            let HeardLogPayload {
                at_ms,
                session,
                sound,
                own_voice,
            } = payload.as_ref();
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=dictation.heard session={session} recorded_ms={} unheard_end_ms={} end_db={} voice_db={} quiet_db={} own_voice={own_voice}",
                sound.recorded_ms, sound.end_ms, sound.end_db, sound.voice_db, sound.quiet_db
            );
        }
        LogEvent::DictationPolished {
            at_ms,
            session,
            polish_ms,
            char_count,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=dictation.polished session={session} polish_ms={polish_ms} char_count={char_count}"
            );
        }
        LogEvent::DictationStyle(payload) => {
            write_ts(out, payload.at_ms);
            let style = payload.style.map_or("selected", Style::as_str);
            let _ = write!(
                out,
                " event=dictation.style session={} style={style} mode=",
                payload.session
            );
            write_token_or_quoted(out, &payload.mode);
            if let Some(rule) = &payload.rule {
                out.push_str(" rule=");
                write_token_or_quoted(out, rule);
            }
            if let Some(id) = &payload.bundle_id {
                out.push_str(" app=");
                write_token_or_quoted(out, id);
            }
        }
        LogEvent::DictationSecretField(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=dictation.field session={} look={}",
                payload.session, payload.moment
            );
            let Some(field) = &payload.field else {
                out.push_str(" field=ordinary");
                return;
            };
            let _ = write!(
                out,
                " field={} why={} holder={}",
                if field.certain { "password" } else { "unsure" },
                field.why.as_str(),
                field.holder.as_str()
            );
            if let Some(role) = &field.role {
                out.push_str(" role=");
                write_token_or_quoted(out, role);
            }
        }
        LogEvent::DictationMade(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=dictation.made session={} version=",
                payload.session
            );
            write_token_or_quoted(out, &payload.made.version);
            out.push_str(" model=");
            write_token_or_quoted(out, &payload.model);
            if let Some(microphone) = payload.made.microphone {
                let _ = write!(
                    out,
                    " mic={} mic_hz={}",
                    microphone.kind.as_str(),
                    microphone.sample_rate
                );
            }
            if let Some(language) = &payload.made.language {
                out.push_str(" language=");
                write_token_or_quoted(out, language);
            }
        }
        LogEvent::RewriteFellBack(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=dictation.rewrite_fell_back session={} mode=",
                payload.session
            );
            write_token_or_quoted(out, &payload.mode);
            let _ = write!(out, " reason={}", payload.reason);
        }
        LogEvent::DictationDelivered(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=dictation.delivered session={} outcome={} audio_ms={}",
                payload.session,
                DictationOutcome::Completed.as_str(),
                payload.audio_ms,
            );
            if let Some(stt_ms) = payload.stt_ms {
                let _ = write!(out, " stt_ms={stt_ms}");
            }
            if let Some(polish_ms) = payload.polish_ms {
                let _ = write!(out, " polish_ms={polish_ms}");
            }
            let _ = write!(out, " deliver_ms={}", payload.deliver_ms);
            match payload.release_to_insert_ms {
                Some(ms) => {
                    let _ = write!(out, " release_to_insert_ms={ms}");
                }
                None => {
                    out.push_str(" release_to_insert_ms=invalid");
                }
            }
            let _ = write!(
                out,
                " char_count={} delivery={}",
                payload.char_count,
                payload.delivery.kind_str()
            );
            if let Some(reason) = payload.delivery.reason() {
                write_failure_reason(out, reason);
            }
        }
        LogEvent::DictationCancelled {
            at_ms,
            session,
            outcome,
            reason,
        } => {
            write_ts(out, *at_ms);
            let reason_str = match reason {
                CancelReason::UserCancelled => "user_cancelled",
                CancelReason::NoAudio => "no_audio",
                CancelReason::EmptyTranscript => "empty_transcript",
            };
            let _ = write!(
                out,
                " event=dictation.cancelled session={session} outcome={} delivery=none reason={reason_str}",
                outcome.as_str()
            );
        }
        LogEvent::DictationFailed(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=dictation.failed session={} outcome={} stage={} audio_ms={} delivery={}",
                payload.session,
                DictationOutcome::Failed.as_str(),
                payload.stage,
                payload.audio_ms,
                payload.delivery.kind_str(),
            );
            write_failure_reason(out, &payload.reason);
        }
        LogEvent::ModelLoaded(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(out, " event=model.loaded kind={}", payload.kind.as_str());
            if let Some(id) = &payload.model_id {
                let field = model_field_name(payload.kind);
                let _ = write!(out, " {field}=");
                write_token_or_quoted(out, id);
            }
            if let Some(load_ms) = payload.load_ms {
                let _ = write!(out, " load_ms={load_ms}");
            }
        }
        LogEvent::ModelLoadFailed(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(
                out,
                " event=model.load_failed kind={}",
                payload.kind.as_str()
            );
            if let Some(id) = &payload.model_id {
                let field = model_field_name(payload.kind);
                let _ = write!(out, " {field}=");
                write_token_or_quoted(out, id);
            }
            write_failure_reason(out, &payload.reason);
        }
        LogEvent::ModelUnloaded(payload) => {
            write_ts(out, payload.at_ms);
            let _ = write!(out, " event=model.unloaded kind={}", payload.kind.as_str());
            if let Some(id) = &payload.model_id {
                let field = model_field_name(payload.kind);
                let _ = write!(out, " {field}=");
                write_token_or_quoted(out, id);
            }
            let _ = write!(out, " reason={}", payload.reason);
        }
        LogEvent::ObserverError(payload) => {
            write_ts(out, payload.at_ms);
            out.push_str(" event=error");
            write_failure_reason(out, &payload.reason);
        }
        LogEvent::HistoryError(payload) => {
            write_ts(out, payload.at_ms);
            out.push_str(" event=history.error");
            write_failure_reason(out, &payload.reason);
        }
        LogEvent::KeptAudioDropped {
            at_ms,
            audio_ms,
            reason,
        } => {
            write_ts(out, *at_ms);
            let _ = write!(
                out,
                " event=history.kept_audio_dropped audio_ms={audio_ms} reason={reason}"
            );
        }
    }
}

fn write_failure_reason(out: &mut String, reason: &FailureReason) {
    let _ = write!(out, " reason_kind={} reason=", reason.kind().as_str());
    write_quoted(out, reason.detail());
}

const fn model_field_name(kind: ModelLoadKind) -> &'static str {
    match kind {
        ModelLoadKind::Speech => "speech_model",
        ModelLoadKind::Llm => "llm_model",
    }
}

fn write_token_or_quoted(out: &mut String, value: &str) {
    if !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
    {
        out.push_str(value);
    } else {
        write_quoted(out, value);
    }
}

fn write_quoted(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\n' | '\r' | '\t' => out.push(' '),
            '"' => out.push('\''),
            '\\' => out.push('/'),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
}

pub(super) fn write_ts(out: &mut String, epoch_ms: u64) {
    let total_secs = epoch_ms / 1_000;
    let millis = epoch_ms % 1_000;
    let days = (total_secs / 86_400) as i64;
    let sec_of_day = total_secs % 86_400;
    let hour = sec_of_day / 3_600;
    let min = (sec_of_day % 3_600) / 60;
    let sec = sec_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    let _ = write!(
        out,
        "{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}.{millis:03}Z"
    );
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}
