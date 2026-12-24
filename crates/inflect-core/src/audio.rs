use serde::{Deserialize, Serialize};

pub const SAMPLE_RATE: u32 = 16_000;
pub const CHANNELS: u16 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioLevel {
    pub rms: f32,
    pub peak: f32,
}

/// The RMS of a voice at an ordinary distance.
const ORDINARY_VOICE: f32 = 0.05;

impl AudioLevel {
    /// The level the bar shows while somebody talks. A soft voice is as good for the recognizer
    /// as an ordinary one, and a flat line would tell the speaker that nothing is heard. So it
    /// is raised towards an ordinary voice, and an ordinary or loud one stays as it is.
    pub fn shown_while_talking(self) -> Self {
        let rms = ORDINARY_VOICE * (self.rms.max(0.0) / ORDINARY_VOICE).cbrt();
        Self {
            rms: self.rms.max(rms.min(ORDINARY_VOICE)),
            ..self
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// How a microphone is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MicrophoneKind {
    BuiltIn,
    Bluetooth,
    Usb,
    /// A program that acts as a microphone.
    Virtual,
    /// An iPhone or iPad used as one.
    Continuity,
    /// Any other, and any a later version names that this one does not know.
    #[serde(other)]
    Other,
}

impl MicrophoneKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "built_in",
            Self::Bluetooth => "bluetooth",
            Self::Usb => "usb",
            Self::Virtual => "virtual",
            Self::Continuity => "continuity",
            Self::Other => "other",
        }
    }
}

/// The microphone of a recording, without its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Microphone {
    pub kind: MicrophoneKind,
    pub sample_rate: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(rms: f32) -> f32 {
        AudioLevel { rms, peak: rms }.shown_while_talking().rms
    }

    #[test]
    fn a_soft_voice_moves_the_bar_and_an_ordinary_one_looks_as_loud_as_it_is() {
        // 20 and 30 dB under an ordinary voice. The bar draws the root of three times this.
        assert!(shown(0.005) > 0.02, "{}", shown(0.005));
        assert!(shown(0.001_6) > 0.013, "{}", shown(0.001_6));
        assert!(shown(0.001_6) < shown(0.005) && shown(0.005) < shown(0.03));
        for rms in [0.05, 0.1, 0.4] {
            assert_eq!(shown(rms), rms);
        }
        assert_eq!(shown(0.0), 0.0);
    }
}
