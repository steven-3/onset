//! Draws the pages of the window into pictures: `cargo run -p inflect-windows --example
//! window-render [folder]`. The words are invented.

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
    use super::sample::{SampleClock, sample_model};
    use inflect_windows::ui::model::{Fix, Model, Msg, Page, SettingsTab};
    use inflect_windows::ui::node::lay_out;
    use inflect_windows::ui::paint::{Still, paint};
    use inflect_windows::ui::picture::PictureCanvas;
    use inflect_windows::ui::view;
    use std::collections::HashMap;
    use std::error::Error;
    use std::path::{Path, PathBuf};

    struct Shot<'a> {
        name: &'a str,
        size: (f32, f32),
        text: f32,
        set: &'a dyn Fn(&mut Model),
    }

    pub fn draw_all() -> Result<(), Box<dyn Error>> {
        let folder = std::env::args_os().nth(1).map_or_else(
            || Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/onset-windows/window"),
            PathBuf::from,
        );
        std::fs::create_dir_all(&folder)?;
        // The size of what is inside the window's own title bar.
        let usual = (1040.0, 668.0);
        let shot = |name, set| Shot {
            name,
            size: usual,
            text: 1.0,
            set,
        };
        let shots = [
            shot("history", &|_: &mut Model| {}),
            shot("history-said", &|m| m.raw = true),
            shot("history-search-nothing", &|m| {
                m.search = "umbrella".to_owned();
                m.entries.clear();
            }),
            shot("history-empty", &|m| m.entries.clear()),
            shot("history-fix", &|m| {
                m.fix = Some(Fix {
                    id: m.entries[0].id.clone(),
                    heard: "Dana".to_owned(),
                    meant: "Dayna".to_owned(),
                    problem: None,
                });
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
                size: (720.0, 900.0),
                text: 1.5,
                set: &|m| m.page = Page::Settings,
            },
            Shot {
                name: "history-small",
                size: (720.0, 480.0),
                text: 1.0,
                set: &|_| {},
            },
        ];
        for shot in &shots {
            for (dark, theme) in [(false, "light"), (true, "dark")] {
                let mut model = sample_model();
                (shot.set)(&mut model);
                let (width, height) = shot.size;
                let mut canvas = PictureCanvas::new(width, height, 2.0, shot.text);
                let page = lay_out(
                    view(&model, &SampleClock),
                    width,
                    height,
                    &HashMap::new(),
                    &mut canvas,
                );
                paint(&page, dark, &Still, &mut canvas);
                let path = folder.join(format!("{}-{theme}.png", shot.name));
                canvas.pixels.save_png(&path)?;
            }
        }
        println!("{}", folder.display());
        Ok(())
    }
}
