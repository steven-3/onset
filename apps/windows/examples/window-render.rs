//! Draws the pages of the window into pictures: `cargo run -p inflect-windows --example
//! window-render [folder] [scale]`. A scale of 1 is a screen at 100%. The words are invented.

#[cfg(windows)]
fn main() {}

#[cfg(not(windows))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pictures::draw_all()
}

#[cfg(not(windows))]
#[path = "support/sample.rs"]
mod sample;

#[cfg(not(windows))]
mod pictures {
    use super::sample::{SampleClock, installed, sample_model};
    use inflect_core::copy::STATUS_NO_SPEECH_MODEL;
    use inflect_core::{ModeKind, PolishBackend, ProviderId, VocabId, find_provider_preset};
    use inflect_windows::model_setup::{ModelState, Problem};
    use inflect_windows::ui::host::{Notice, Tone, WindowCommand};
    use inflect_windows::ui::model::{HEARD_FIELD, MEANT_FIELD, Model, Msg, Page, SettingsTab};
    use inflect_windows::ui::modes::{ModeMsg, Tried};
    use inflect_windows::ui::node::lay_out;
    use inflect_windows::ui::paint::{Live, paint};
    use inflect_windows::ui::picture::PictureCanvas;
    use inflect_windows::ui::services::{KEY_FIELD, ServiceMsg, Verdict};
    use inflect_windows::ui::view;
    use inflect_windows::ui::vocabulary::WordMsg;
    use std::collections::HashMap;
    use std::error::Error;
    use std::path::{Path, PathBuf};

    struct Shot<'a> {
        name: &'a str,
        size: (f32, f32),
        text: f32,
        /// The part under the pointer.
        over: &'a str,
        set: &'a dyn Fn(&mut Model),
    }

    struct Over<'a>(&'a str);

    impl Live for Over<'_> {
        fn hover(&self, id: &str) -> f32 {
            f32::from(!id.is_empty() && self.0 == id)
        }

        fn press(&self, _: &str) -> f32 {
            0.0
        }

        fn on(&self, _: &str, on: bool) -> f32 {
            f32::from(on)
        }

        fn focus(&self, _: &str) -> bool {
            false
        }
    }

    fn connect(m: &mut Model, id: &str) {
        let preset = find_provider_preset(id).expect("a known service");
        let service = preset.to_config(None, None);
        m.host.settings.providers.push(service);
        let notes = m.host.settings.modes.last_mut().expect("a mode");
        notes.polish = PolishBackend::Llm(ProviderId::new(id));
    }

    fn nothing_installed(m: &mut Model) {
        m.installed = Some(Vec::new());
        m.host.status = STATUS_NO_SPEECH_MODEL.to_owned();
        m.host.tone = Tone::Trouble;
        m.host.hint = None;
        m.host.models.speech = ModelState::Missing(None);
        m.host.models.rewrite = ModelState::Missing(None);
    }

    pub fn draw_all() -> Result<(), Box<dyn Error>> {
        let folder = std::env::args_os().nth(1).map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/onset-windows/window"),
            PathBuf::from,
        );
        let scale: f32 = std::env::args().nth(2).map_or(Ok(2.0), |it| it.parse())?;
        std::fs::create_dir_all(&folder)?;
        // The size of what is inside the window's own title bar.
        let usual = (1040.0, 668.0);
        let shot = |name, set| Shot {
            name,
            size: usual,
            text: 1.0,
            over: "",
            set,
        };
        let row_over = format!("entry.{}", sample_model().entries[1].id.as_str());
        let shots = [
            Shot {
                over: &row_over,
                ..shot("history", &|_: &mut Model| {})
            },
            shot("history-long", &|m| {
                let long = "Before the review, list every open question with its owner. ".repeat(9);
                m.entries[0].final_text = long.clone();
                m.entries[1].final_text = long;
                m.entries[2].final_text = "Supercalifragilistic".repeat(12);
                m.entries[3].final_text =
                    "Eine Zeile.\nNoch eine Zeile mit Größen.\n日本語の行".to_owned();
                m.search = "review".to_owned();
                m.older = true;
                let app = m.entries[2].app.as_mut().expect("an app");
                app.app_name = "The Extremely Long Name of a Program That Nobody Can Say".repeat(2);
                m.host.status = "Shortcut unavailable: another app uses it".to_owned();
                m.host.tone = Tone::Trouble;
                m.host.hint = None;
                m.host.notice = Some(Notice {
                    words: "Turn on \"Let desktop apps access your microphone\".".to_owned(),
                    action: Some((
                        "Open microphone settings".to_owned(),
                        WindowCommand::OpenMicrophoneSettings,
                    )),
                });
                m.failure = Some(Notice::new("Could not copy the dictation"));
            }),
            shot("history-said", &|m| m.raw = true),
            shot("history-search-nothing", &|m| {
                m.search = "umbrella".to_owned();
                m.entries.clear();
            }),
            shot("history-empty", &|m| m.entries.clear()),
            shot("history-fix", &|m| {
                m.update(Msg::Fix(m.entries[0].id.clone()));
                m.update(Msg::Typed(HEARD_FIELD, "Dana".to_owned()));
                m.update(Msg::Typed(MEANT_FIELD, "Dayna".to_owned()));
            }),
            Shot {
                over: "mode.professional",
                size: (usual.0, 900.0),
                ..shot("modes", &|m| m.page = Page::Modes)
            },
            shot("modes-no-model", &|m| {
                m.page = Page::Modes;
                m.host.models.rewrite = ModelState::Missing(None);
                m.installed = Some(m.catalog.iter().take(1).map(installed).collect());
            }),
            shot("modes-long", &|m| {
                m.page = Page::Modes;
                let mode = m.host.settings.modes.last_mut().expect("a mode");
                mode.name = "Letters to the housing office and everyone who works there".repeat(3);
                mode.kind = ModeKind::Custom {
                    instructions: "Keep it brief, name the flat and ask for an answer. ".repeat(9),
                };
                m.host.settings.mode = mode.id.clone();
            }),
            shot("mode-new", &|m| {
                m.page = Page::Modes;
                m.update(Msg::Mode(ModeMsg::New));
            }),
            shot("mode-edit", &|m| {
                m.page = Page::Modes;
                connect(m, "ollama");
                m.update(Msg::Mode(ModeMsg::Edit("meeting".into())));
            }),
            shot("mode-built-in", &|m| {
                m.page = Page::Modes;
                m.update(Msg::Mode(ModeMsg::Edit("prompt".into())));
            }),
            shot("mode-delete", &|m| {
                m.page = Page::Modes;
                m.update(Msg::Mode(ModeMsg::Delete("meeting".into())));
            }),
            shot("mode-try", &|m| {
                m.page = Page::Modes;
                m.update(Msg::Mode(ModeMsg::OpenTry("professional".into())));
                m.update(Msg::Mode(ModeMsg::Try));
                let tried = Tried {
                    words: "Could we move the meeting to 2 PM?".to_owned(),
                    rules_only: false,
                };
                m.update(Msg::Mode(ModeMsg::Tried(m.asked, Ok(tried))));
            }),
            Shot {
                over: "word.Hugging Face",
                ..shot("vocabulary", &|m| m.page = Page::Vocabulary)
            },
            shot("vocabulary-empty", &|m| {
                m.page = Page::Vocabulary;
                m.words.clear();
            }),
            shot("word-edit", &|m| {
                m.page = Page::Vocabulary;
                m.update(Msg::Word(WordMsg::Edit(VocabId::new("NoteSector"))));
            }),
            shot("word-delete", &|m| {
                m.page = Page::Vocabulary;
                m.update(Msg::Word(WordMsg::Delete(VocabId::new("NoteSector"))));
            }),
            Shot {
                over: "model.cohere-transcribe-2.0-nano",
                size: (usual.0, 860.0),
                ..shot("models", &|m| {
                    m.page = Page::Models;
                    connect(m, "openai");
                })
            },
            Shot {
                size: (usual.0, 860.0),
                ..shot("models-downloading", &|m| {
                    m.page = Page::Models;
                    m.installed = Some(m.catalog.iter().take(1).map(installed).collect());
                    m.host.models.rewrite = ModelState::Downloading(Some(38));
                    let space = ModelState::Missing(Some(Problem::Unreachable));
                    m.host.models.others = vec![(1, ModelState::Queued), (2, space)];
                })
            },
            Shot {
                size: (usual.0, 860.0),
                ..shot("models-none", &|m| {
                    m.page = Page::Models;
                    nothing_installed(m);
                })
            },
            shot("service-new", &|m| {
                m.page = Page::Models;
                m.update(Msg::Service(ServiceMsg::Open("openai".to_owned())));
                m.update(Msg::Typed(KEY_FIELD, "invented-sample-key".to_owned()));
            }),
            shot("service-connected", &|m| {
                m.page = Page::Models;
                connect(m, "ollama");
                m.update(Msg::Service(ServiceMsg::Open("ollama".to_owned())));
                m.update(Msg::Service(ServiceMsg::Test));
                let verdict = Verdict {
                    works: false,
                    name: "Unreachable",
                    detail: "Nothing answers at this address. Is the server running?".to_owned(),
                };
                m.update(Msg::Service(ServiceMsg::Tested(m.asked, verdict)));
            }),
            shot("settings-general", &|m| m.page = Page::Settings),
            shot("settings-privacy", &|m| {
                m.update(Msg::Tab(SettingsTab::Privacy));
            }),
            shot("settings-about", &|m| {
                m.update(Msg::Tab(SettingsTab::About));
            }),
            Shot {
                name: "settings-large-text",
                size: (760.0, 900.0),
                text: 1.5,
                over: "",
                set: &|m| m.page = Page::Settings,
            },
            Shot {
                size: (760.0, 900.0),
                text: 1.5,
                ..shot("models-large-text", &|m| m.page = Page::Models)
            },
            shot("vocabulary-long", &|m| {
                m.page = Page::Vocabulary;
                m.words[0].term = "Donaudampfschifffahrtsgesellschaft".repeat(4);
                m.words[1].heard_as = vec!["hugging phase".to_owned(); 30];
            }),
            Shot {
                size: (760.0, 1100.0),
                text: 2.25,
                ..shot("history-largest-text", &|_| {})
            },
            Shot {
                size: (760.0, 480.0),
                ..shot("mode-edit-small", &|m| {
                    m.page = Page::Modes;
                    m.update(Msg::Mode(ModeMsg::Edit("meeting".into())));
                })
            },
            Shot {
                size: (760.0, 480.0),
                ..shot("vocabulary-small", &|m| m.page = Page::Vocabulary)
            },
            Shot {
                name: "history-small",
                size: (760.0, 480.0),
                text: 1.0,
                over: "",
                set: &|_| {},
            },
        ];
        for shot in &shots {
            for (dark, theme) in [(false, "light"), (true, "dark")] {
                let mut model = sample_model();
                (shot.set)(&mut model);
                let (width, height) = shot.size;
                let mut canvas = PictureCanvas::new(width, height, scale, shot.text);
                let page = lay_out(
                    view(&model, &SampleClock),
                    width,
                    height,
                    &HashMap::new(),
                    &mut canvas,
                );
                paint(&page, dark, &Over(shot.over), &mut canvas);
                let path = folder.join(format!("{}-{theme}.png", shot.name));
                canvas.pixels.save_png(&path)?;
            }
        }
        println!("{}", folder.display());
        Ok(())
    }
}
