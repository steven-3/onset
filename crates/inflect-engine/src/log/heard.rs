//! How loud the parts of a recording are, for the log. No sound and no word is in it.

/// Loudness in whole dB below the loudest a sample can be. `NOTHING` is digital silence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heard {
    pub recorded_ms: u64,
    /// What came after the last sound that was taken for a voice.
    pub end_ms: u64,
    /// The loudest 100 ms of that.
    pub end_db: i64,
    /// The loudest 100 ms of the last seconds of the voice.
    pub voice_db: i64,
    /// The quietest 100 ms of all.
    pub quiet_db: i64,
}

pub const NOTHING: i64 = -120;
const PART: usize = 1_600;
const VOICE: usize = 5 * 16_000;

/// `end` is where the last voice ended in `samples`. 0 when there was none.
pub fn heard(samples: &[f32], end: usize) -> Heard {
    let until = end.min(samples.len());
    Heard {
        recorded_ms: samples.len() as u64 / 16,
        end_ms: (samples.len() - until) as u64 / 16,
        end_db: range(&samples[until..]).1,
        voice_db: range(&samples[until.saturating_sub(VOICE)..until]).1,
        quiet_db: range(samples).0,
    }
}

/// The quietest and the loudest part.
fn range(samples: &[f32]) -> (i64, i64) {
    let mut parts = samples
        .as_chunks::<PART>()
        .0
        .iter()
        .map(|part| part.iter().map(|s| s * s).sum::<f32>());
    let Some(first) = parts.next() else {
        return (NOTHING, NOTHING);
    };
    let (least, most) = parts.fold((first, first), |(least, most), power| {
        (least.min(power), most.max(power))
    });
    (decibels(least), decibels(most))
}

fn decibels(power: f32) -> i64 {
    let mean = power / PART as f32;
    if mean <= 1e-12 {
        NOTHING
    } else {
        (10.0 * mean.log10()).round() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::log::{HeardLogPayload, LogEvent, format_log_event};

    fn tone(level: f32, long: usize) -> Vec<f32> {
        (0..long)
            .map(|i| if i % 2 == 0 { level } else { -level })
            .collect()
    }

    #[test]
    fn the_end_of_a_recording_says_whether_it_was_words_silence_or_nothing() {
        let missed = heard(&[tone(0.1, 32_000), tone(0.05, 16_000)].concat(), 32_000);
        assert_eq!(
            missed,
            Heard {
                recorded_ms: 3_000,
                end_ms: 1_000,
                end_db: -26,
                voice_db: -20,
                quiet_db: -26,
            }
        );
        let dead = heard(&[tone(0.1, 32_000), tone(0.0, 16_000)].concat(), 32_000);
        assert_eq!(
            (dead.end_db, dead.voice_db, dead.quiet_db),
            (NOTHING, -20, NOTHING)
        );
        // Let go right after the last word, nothing recorded, and an end past the sound.
        assert_eq!(heard(&tone(0.1, 32_000), 40_000).end_ms, 0);
        assert_eq!(heard(&[], 0).recorded_ms, 0);

        let mut line = String::new();
        format_log_event(
            &LogEvent::DictationHeard(Box::new(HeardLogPayload {
                at_ms: 0,
                session: 7,
                sound: missed,
                own_voice: true,
            })),
            &mut line,
        );
        assert!(
            line.ends_with(" event=dictation.heard session=7 recorded_ms=3000 unheard_end_ms=1000 end_db=-26 voice_db=-20 quiet_db=-26 own_voice=true"),
            "{line}"
        );
    }
}
