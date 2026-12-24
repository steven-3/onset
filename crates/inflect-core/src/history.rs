use crate::audio::Microphone;
use crate::ids::{HistoryId, ModeId, ModelId};
use crate::page::WebPage;
use crate::secret_field::SecretField;
use crate::style::AppliedStyle;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

/// Any latency duration above 10 minutes indicates a clock mismatch or jump,
/// not a real key-down-to-audio or release-to-insert duration.
pub const MAX_VALID_LATENCY_MS: u64 = 600_000;

/// Computes `end_ms - start_ms` in milliseconds, returning `None` if clocks went
/// backwards or the result exceeds [`MAX_VALID_LATENCY_MS`].
pub fn checked_latency_ms(end_ms: u64, start_ms: u64) -> Option<u32> {
    let delta = end_ms.checked_sub(start_ms)?;
    if delta > MAX_VALID_LATENCY_MS {
        return None;
    }
    u32::try_from(delta).ok()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppContext {
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub window_title: Option<String>,
    pub is_secure_field: bool,
    /// Why `is_secure_field` is set, where the platform can say. It is never saved.
    #[serde(skip)]
    pub secret: Option<SecretField>,
    /// The web page the cursor is in, for the style. `None` in an app that shows none. It is
    /// never saved.
    #[serde(skip)]
    pub page: Option<WebPage>,
}

impl AppContext {
    /// Why the words may not go into the focused field. `None` for an ordinary one.
    pub fn secret_field(&self) -> Option<SecretField> {
        self.is_secure_field
            .then(|| self.secret.clone().unwrap_or(SecretField::password()))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timings {
    pub key_down_to_first_sample_ms: Option<u32>,
    pub stt_ms: Option<u32>,
    pub polish_ms: Option<u32>,
    pub deliver_ms: Option<u32>,
    pub release_to_insert_ms: Option<u32>,
}

/// What happened to a dictation's text. History keeps every dictation that produced text,
/// whether or not it reached the app the user was typing in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HistoryStatus {
    /// Pasted into the app, or left on the clipboard as the settings asked.
    #[default]
    Delivered,
    /// The text never reached the app.
    NotPasted(NotPastedReason),
    /// The user cancelled the dictation. Its text was never pasted or copied.
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotPastedReason {
    /// The text never reached the app or the clipboard. Pasting and copying failed, or the
    /// dictation did, and its recording was turned into text afterwards.
    DeliveryFailed,
    /// The focused field takes passwords, or Onset could not tell whether it does
    /// (`HistoryEntry::blocked_by`), so nothing was pasted into it.
    SecureField,
}

/// How the rewrite a dictation's mode asks a language model for went. Holds none of its words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rewrite {
    pub outcome: RewriteOutcome,
    /// A connected service was asked, not the model on this computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service: bool,
}

impl Rewrite {
    /// A rewrite that was up to the model on this computer.
    pub const fn here(outcome: RewriteOutcome) -> Self {
        Self {
            outcome,
            service: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RewriteOutcome {
    /// The model's text went out.
    Used,
    /// Parts of the model's text went out, and the rules' text for the rest.
    PartlyUsed,
    /// No language model was there that can do what the mode asks for.
    NoModel,
    /// The model's text was turned down, with the short reason the log gives.
    Refused(String),
    TooSlow,
    ModelError,
    /// The model was still being loaded when the time was up.
    StillLoading,
}

impl RewriteOutcome {
    /// Why the rules' text went out instead, as the log says it. `None` when the model's did.
    pub fn fell_back(&self) -> Option<&str> {
        match self {
            Self::Used | Self::PartlyUsed => None,
            Self::NoModel => Some("no_model"),
            Self::Refused(reason) => Some(reason),
            Self::TooSlow => Some("too_slow"),
            Self::ModelError => Some("model_error"),
            Self::StillLoading => Some("model_loading"),
        }
    }
}

/// A later version may say something about a rewrite this one does not know. The entry still
/// loads, without it.
fn known_rewrite<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Rewrite>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Read {
        Known(Rewrite),
        Unknown(IgnoredAny),
    }
    Ok(match Read::deserialize(from)? {
        Read::Known(rewrite) => Some(rewrite),
        Read::Unknown(_) => None,
    })
}

/// What made a dictation, besides its speech model: so that records of different versions and
/// microphones can be told apart. Holds no words, and no name anybody gave a device.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Made {
    /// The version of the app, with its build and channel.
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<Microphone>,
    /// The language the recognizer named, when it names one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: HistoryId,
    pub created_at: u64,
    pub raw_text: String,
    pub final_text: String,
    pub mode: ModeId,
    pub model: ModelId,
    pub app: Option<AppContext>,
    pub audio_ms: u32,
    pub timings: Timings,
    /// Entries written before this field existed were all delivered.
    #[serde(default)]
    pub status: HistoryStatus,
    /// A password field was focused at some point of the dictation: at key down, at release,
    /// at cancel or at the paste. Its words reach no language model, and the menu never shows
    /// them, wherever they were pasted. Also set when Onset could not tell to the end.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    /// The app that kept typing private when the words were not pasted, in words for the user.
    /// Absent when the field itself takes passwords.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<String>,
    /// The style an app rule chose. `mode` is then that style's mode. Absent when the selected
    /// mode applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<AppliedStyle>,
    /// How the language model's rewrite went. Absent in a mode that rules alone write, in a
    /// dictation cancelled before its rewrite ended, and in entries written before this field.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "known_rewrite"
    )]
    pub rewrite: Option<Rewrite>,
    /// Absent in entries written before this field existed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<Made>,
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. Cross-clock subtraction (wall-clock epoch minus uptime clock) saturates to u32::MAX instead of None.
    // 2. Backwards clock jump (end < start) silently clamps to 0 instead of returning None.
    // 3. Boundary values (0 ms, MAX_VALID_LATENCY_MS, MAX_VALID_LATENCY_MS + 1) misclassified.

    #[test]
    fn checked_latency_rejects_backwards_and_absurd_durations() {
        assert_eq!(checked_latency_ms(1_000, 1_000), Some(0));
        assert_eq!(checked_latency_ms(1_125, 1_000), Some(125));
        assert_eq!(
            checked_latency_ms(1_000 + MAX_VALID_LATENCY_MS, 1_000),
            Some(MAX_VALID_LATENCY_MS as u32)
        );
        assert_eq!(
            checked_latency_ms(1_000 + MAX_VALID_LATENCY_MS + 1, 1_000),
            None
        );
        // Backwards clock jump must be absent, never 0.
        assert_eq!(checked_latency_ms(999, 1_000), None);
        // Wall-clock epoch (~2026) minus uptime clock (~2 min) must be absent, never u32::MAX.
        assert_eq!(checked_latency_ms(1_766_142_485_000, 120_000), None);
    }

    const OLD_ENTRY: &str = r#""id":"h1","created_at":1,"raw_text":"um hi","final_text":"Hi","mode":"prompt","model":"nano","app":null,"audio_ms":900,"timings":{}"#;

    #[test]
    fn an_entry_loads_whatever_it_says_about_its_rewrite() {
        // Written before the field existed, and by a later version that knows more outcomes.
        for (extra, expected) in [
            ("", None),
            (r#","rewrite":{"outcome":"asked_twice"}"#, None),
            (r#","rewrite":7"#, None),
            (
                r#","rewrite":{"outcome":"no_model","later":true}"#,
                Some(Rewrite::here(RewriteOutcome::NoModel)),
            ),
        ] {
            let entry: HistoryEntry = serde_json::from_str(&format!("{{{OLD_ENTRY}{extra}}}"))
                .unwrap_or_else(|err| panic!("{extra}: {err}"));
            assert_eq!(entry.final_text, "Hi");
            assert_eq!(entry.rewrite, expected, "{extra}");
        }
    }

    #[test]
    fn an_entry_keeps_how_its_rewrite_went() {
        let mut entry: HistoryEntry = serde_json::from_str(&format!("{{{OLD_ENTRY}}}")).unwrap();
        assert!(!serde_json::to_string(&entry).unwrap().contains("rewrite"));
        for outcome in [
            RewriteOutcome::Used,
            RewriteOutcome::PartlyUsed,
            RewriteOutcome::NoModel,
            RewriteOutcome::Refused("dropped_content".to_owned()),
            RewriteOutcome::TooSlow,
            RewriteOutcome::ModelError,
            RewriteOutcome::StillLoading,
        ] {
            for service in [false, true] {
                entry.rewrite = Some(Rewrite {
                    outcome: outcome.clone(),
                    service,
                });
                let line = serde_json::to_string(&entry).unwrap();
                assert_eq!(
                    serde_json::from_str::<HistoryEntry>(&line).unwrap(),
                    entry,
                    "{line}"
                );
            }
        }
    }
}
