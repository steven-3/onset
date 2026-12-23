//! What Onset's dialogs say, and whether this PC's processor can run Onset. The dialogs are the
//! standard Windows message box (`dialogs.rs`), so all there is to decide is their words.

use crate::model_setup::{ModelRole, Problem};
use crate::tray_model::OPEN_MICROPHONE_SETTINGS;
use inflect_core::copy::{model_rewrite_question, model_speech_question, size_label};

pub const PROCESSOR_TOO_OLD: &str = "This PC's processor cannot run Onset";

/// The instructions the two model helpers are built for (`scripts/build-windows-cross.sh`).
/// Without one of them a helper ends as soon as it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Processor {
    pub avx2: bool,
    pub fma: bool,
    pub f16c: bool,
}

impl Processor {
    pub fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        return Self {
            avx2: std::arch::is_x86_feature_detected!("avx2"),
            fma: std::arch::is_x86_feature_detected!("fma"),
            f16c: std::arch::is_x86_feature_detected!("f16c"),
        };
        // Another processor runs helpers built for it.
        #[cfg(not(target_arch = "x86_64"))]
        Self {
            avx2: true,
            fma: true,
            f16c: true,
        }
    }

    pub fn can_run_onset(self) -> bool {
        self.avx2 && self.fma && self.f16c
    }
}

/// What stands between the person and a first dictation besides the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Microphone {
    Ready,
    Blocked,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    SpeechQuestion {
        bytes: u64,
    },
    RewriteQuestion {
        bytes: u64,
    },
    Welcome {
        shortcut: String,
        microphone: Microphone,
    },
    DownloadFailed {
        role: ModelRole,
        problem: Problem,
    },
    ProcessorTooOld,
}

impl Dialog {
    /// Whether it has Yes and No instead of OK.
    pub fn is_question(&self) -> bool {
        matches!(
            self,
            Self::SpeechQuestion { .. } | Self::RewriteQuestion { .. }
        )
    }

    pub fn is_warning(&self) -> bool {
        matches!(self, Self::DownloadFailed { .. } | Self::ProcessorTooOld)
    }

    /// Whether it may take the keyboard. The first words may come minutes after the download was
    /// asked for, when the person types somewhere else.
    pub fn takes_focus(&self) -> bool {
        !matches!(self, Self::Welcome { .. })
    }

    pub fn text(&self) -> String {
        match self {
            Self::SpeechQuestion { bytes } => model_speech_question(*bytes),
            Self::RewriteQuestion { bytes } => model_rewrite_question(*bytes),
            Self::Welcome {
                shortcut,
                microphone,
            } => {
                let microphone = match microphone {
                    Microphone::Ready => String::new(),
                    Microphone::Blocked => format!(
                        "Windows blocks the microphone right now. Click the Onset icon and choose \
                         {OPEN_MICROPHONE_SETTINGS}.\n\n"
                    ),
                    Microphone::None => {
                        "This PC has no microphone yet. Connect one first.\n\n".to_owned()
                    }
                };
                format!(
                    "Onset is ready.\n\n\
                     1. Click where you want the text, such as in an email.\n\
                     2. Hold {shortcut} and speak.\n\
                     3. Let go. Your words appear where the cursor is.\n\n\
                     {microphone}\
                     Onset is the icon near the clock. If you do not see it, click the small \
                     arrow there.\n\n\
                     To use another key, click the Onset icon, then Settings, then Hold to talk."
                )
            }
            Self::DownloadFailed { role, problem } => {
                let model = match role {
                    ModelRole::Speech => "speech model",
                    ModelRole::Rewrite => "rewriting model",
                };
                let menu = match role {
                    ModelRole::Speech => "click the Onset icon near the clock and choose Download",
                    ModelRole::Rewrite => {
                        "right-click the Onset icon near the clock, then Settings, and choose Download"
                    }
                };
                let why = match problem {
                    Problem::Unreachable | Problem::Interrupted => format!(
                        "No answer came from the internet. Check that this PC is connected.\n\n\
                         Onset tries again by itself in the next few minutes. To try now, {menu}."
                    ),
                    Problem::Refused => format!(
                        "The server that has it answered with a fault. This PC is fine.\n\n\
                         Onset tries again by itself in the next few minutes. To try now, {menu}."
                    ),
                    Problem::NotTrusted => format!(
                        "Windows does not trust the connection. A security program or a wrong \
                         clock may be in the way.\n\n\
                         Check the date and time of this PC. If they are right, look for a \
                         message from your security program. Then {menu}."
                    ),
                    Problem::NoSpace(short) => format!(
                        "It needs {} of free disk space, and this PC has {}. Delete some files \
                         you do not need. Then {menu}.",
                        size_label(short.needed),
                        size_label(short.free)
                    ),
                    // Said after another try only. The menu has it before that.
                    Problem::DoesNotLoad => {
                        return format!(
                            "The speech model is on this PC, but it does not start.\n\n\
                             Restart this PC, then {menu}. If that does not help, install Onset \
                             again."
                        );
                    }
                    Problem::Damaged => {
                        format!("What came was damaged and is deleted. To try again, {menu}.")
                    }
                    Problem::Other => {
                        format!("The file could not be saved on this PC. To try again, {menu}.")
                    }
                };
                format!("Onset could not download the {model}.\n\n{why}")
            }
            Self::ProcessorTooOld => format!(
                "{PROCESSOR_TOO_OLD}.\n\n\
                 Onset turns speech into text on the PC itself. For that it needs a processor \
                 with AVX2, which most PCs made since 2015 have. This one does not have it, so \
                 nothing is downloaded.\n\n\
                 You can remove Onset in Windows Settings, under Apps."
            ),
        }
    }
}

/// Why the last download ended, as one line of the menu. The bar shows its first sentence.
pub fn problem_line(problem: Problem) -> String {
    match problem {
        Problem::Unreachable => "Download failed: no internet".to_owned(),
        Problem::Interrupted => "Download stopped: no internet".to_owned(),
        Problem::NotTrusted => "Download failed: not trusted. A security program or a wrong \
                                clock may be in the way."
            .to_owned(),
        Problem::Refused => "Download failed: server fault".to_owned(),
        Problem::DoesNotLoad => "The speech model did not load".to_owned(),
        Problem::Damaged => "Download failed: the file was damaged".to_owned(),
        Problem::NoSpace(short) => format!(
            "Not enough disk space. {} needed, {} free.",
            size_label(short.needed),
            size_label(short.free)
        ),
        Problem::Other => "Download failed: could not save the file".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use inflect_models::SpaceShort;

    // Failure modes covered:
    // 1. A processor without one of the three passes, and the helper then crashes at each start.
    // 2. A dialog names another shortcut than the one that is set, or leaves out a microphone
    //    that cannot be used.
    // 3. A dialog does not say its size, its reason or what to do next.
    // 4. The first words take the keyboard while the person types elsewhere.
    // 5. A sentence has a word nobody outside the project knows, or an exclamation mark.

    const SHORT: SpaceShort = SpaceShort {
        needed: 544_574_496,
        free: 120_000_000,
    };

    fn welcome(shortcut: &str, microphone: Microphone) -> Dialog {
        Dialog::Welcome {
            shortcut: shortcut.to_owned(),
            microphone,
        }
    }

    fn every_dialog() -> Vec<Dialog> {
        let mut all = vec![
            Dialog::SpeechQuestion { bytes: 527_797_280 },
            Dialog::RewriteQuestion {
                bytes: 1_117_320_736,
            },
            Dialog::ProcessorTooOld,
        ];
        for microphone in [Microphone::Ready, Microphone::Blocked, Microphone::None] {
            all.push(welcome("Right Ctrl", microphone));
        }
        for role in [ModelRole::Speech, ModelRole::Rewrite] {
            for problem in [
                Problem::Unreachable,
                Problem::Interrupted,
                Problem::NotTrusted,
                Problem::Refused,
                Problem::Damaged,
                Problem::NoSpace(SHORT),
                Problem::DoesNotLoad,
                Problem::Other,
            ] {
                all.push(Dialog::DownloadFailed { role, problem });
            }
        }
        all
    }

    #[test]
    fn a_processor_needs_all_three() {
        let all = Processor {
            avx2: true,
            fma: true,
            f16c: true,
        };
        assert!(all.can_run_onset());
        assert!(!Processor { avx2: false, ..all }.can_run_onset());
        assert!(!Processor { fma: false, ..all }.can_run_onset());
        assert!(!Processor { f16c: false, ..all }.can_run_onset());
    }

    #[test]
    fn the_words_are_for_someone_who_never_saw_the_app() {
        for dialog in every_dialog() {
            let text = dialog.text();
            for word in [
                "!", "GGUF", "Cohere", "Qwen", "inflect", "LLM", "SHA", "error",
            ] {
                assert!(!text.contains(word), "{word} in {text}");
            }
            assert!(!text.contains("  ") && !text.contains(" \n"), "{text:?}");
        }
    }

    #[test]
    fn the_questions_say_the_size_and_ask() {
        for (dialog, size) in [
            (Dialog::SpeechQuestion { bytes: 527_797_280 }, "528 MB"),
            (
                Dialog::RewriteQuestion {
                    bytes: 1_117_320_736,
                },
                "1.1 GB",
            ),
        ] {
            assert!(dialog.is_question() && dialog.takes_focus());
            let text = dialog.text();
            assert!(
                text.contains(size) && text.ends_with("Download it now?"),
                "{text}"
            );
        }
        assert!(
            Dialog::SpeechQuestion { bytes: 1 }
                .text()
                .contains("on this PC, without the internet")
        );
    }

    #[test]
    fn the_first_words_name_the_shortcut_that_is_set_and_a_microphone_that_is_not_ready() {
        let text = welcome("Ctrl + Space", Microphone::Ready).text();
        assert!(text.contains("Hold Ctrl + Space and speak"), "{text}");
        assert!(!text.contains("Right Ctrl") && !text.contains("microphone"));
        let text = welcome("F8", Microphone::Blocked).text();
        assert!(text.contains("choose Open microphone settings"), "{text}");
        let text = welcome("F8", Microphone::None).text();
        assert!(text.contains("no microphone yet"), "{text}");
        assert!(!welcome("F8", Microphone::Ready).takes_focus());
    }

    #[test]
    fn a_failure_says_why_and_what_to_do() {
        let text = |problem| {
            Dialog::DownloadFailed {
                role: ModelRole::Speech,
                problem,
            }
            .text()
        };
        assert!(text(Problem::Unreachable).contains("tries again by itself"));
        let broken = text(Problem::DoesNotLoad);
        assert!(
            broken.contains("Restart this PC") && !broken.contains("download the"),
            "{broken}"
        );
        let refused = text(Problem::Refused);
        assert!(refused.contains("tries again by itself") && !refused.contains("connected"));
        let untrusted = text(Problem::NotTrusted);
        assert!(
            untrusted.contains("security program") && untrusted.contains("date and time"),
            "{untrusted}"
        );
        assert!(!untrusted.contains("by itself") && !untrusted.contains("connected"));
        let space = text(Problem::NoSpace(SHORT));
        assert!(
            space.contains("needs 545 MB") && space.contains("has 120 MB"),
            "{space}"
        );
        assert!(!space.contains("by itself"), "nothing tries again: {space}");
        assert_eq!(
            problem_line(Problem::NoSpace(SHORT)),
            "Not enough disk space. 545 MB needed, 120 MB free."
        );
    }
}
