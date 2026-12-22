use crate::ids::{HistoryId, ModeId, ModelId};
use crate::style::AppliedStyle;
use serde::{Deserialize, Serialize};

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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppContext {
    pub bundle_id: Option<String>,
    pub app_name: String,
    pub window_title: Option<String>,
    pub is_secure_field: bool,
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
    /// The focused field takes passwords, so nothing was pasted into it.
    SecureField,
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
    /// them, wherever they were pasted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sensitive: bool,
    /// The style an app rule chose. `mode` is then that style's mode. Absent when the selected
    /// mode applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<AppliedStyle>,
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
}
