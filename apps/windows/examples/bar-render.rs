use inflect_windows::{BarState, Levels, PermissionKind, RecordingTrigger, Stage, Theme, draw};
use std::error::Error;
use std::path::Path;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

fn recording(trigger: RecordingTrigger, seconds: u32, samples: &[f32]) -> BarState {
    let mut levels = Levels::default();
    for &sample in samples {
        levels.push(sample);
    }
    BarState::Recording {
        trigger,
        seconds,
        levels,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    use BarState::*;
    use RecordingTrigger::*;
    let states = [
        (
            "recording",
            recording(
                Hold,
                14,
                &[
                    0.00, 0.01, 0.04, 0.14, 0.09, 0.38, 0.74, 0.21, 0.06, 0.03, 0.00, 0.03, 0.11,
                    0.35, 0.91, 0.56, 0.15, 0.27, 0.07, 0.01, 0.0, 0.03, 0.17, 0.09, 0.38, 0.69,
                    0.24, 0.1, 0.02, 0.01, 0.0, 0.04, 0.01,
                ],
            ),
        ),
        (
            "locked",
            recording(
                HandsFree,
                72,
                &[
                    0.01, 0.04, 0.21, 0.08, 0.01, 0.00, 0.00, 0.02, 0.13, 0.38, 0.65, 0.2, 0.09,
                    0.18, 0.08, 0.01, 0.0, 0.03, 0.1, 0.48, 0.78, 0.16, 0.22, 0.04, 0.01, 0.00,
                    0.06, 0.24, 0.09, 0.33, 0.11, 0.04, 0.0,
                ],
            ),
        ),
        ("listening", recording(Hold, 0, &[])),
        ("hint", Hint("Right Ctrl".into())),
        ("transcribing", Working(Stage::Transcribing)),
        ("rewriting", Working(Stage::Rewriting)),
        ("inserting", Working(Stage::Inserting)),
        ("copying", Working(Stage::Copying)),
        ("copied", Copied),
        ("inserted-app", Inserted(Some("Notepad".into()))),
        ("inserted", Inserted(None)),
        (
            "permission-microphone",
            Permission(PermissionKind::Microphone),
        ),
        (
            "permission-accessibility",
            Permission(PermissionKind::Accessibility),
        ),
        (
            "permission-input",
            Permission(PermissionKind::InputMonitoring),
        ),
        (
            "no-model",
            NoModel("No speech model: click the Onset icon".to_owned()),
        ),
        (
            "error",
            Error("Microphone disconnected. Check your cable.".into()),
        ),
    ];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/onset-windows/bar");
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    let sample = draw(&states[0].1, Theme::Light, 1.0)?.pixels;
    let (w, h) = (sample.width(), sample.height());
    let rows = (states.len() - 2).div_ceil(2) as u32;
    let mut sheet = Pixmap::new(4 * w + 112, (4 + rows) * h + 132).unwrap();
    sheet.fill(Color::from_rgba8(226, 225, 222, 255));
    for (index, (name, state)) in states.iter().enumerate() {
        for (column, (theme, mode)) in [(Theme::Light, "light"), (Theme::Dark, "dark")]
            .into_iter()
            .enumerate()
        {
            for scale in [1, 2] {
                let frame = draw(state, theme, scale as f32)?;
                frame
                    .pixels
                    .save_png(dir.join(format!("{name}-{mode}@{scale}x.png")))?;
                // Give live recording and hands-free the top two rows at 2x.
                let col = column as u32;
                let i = index as u32;
                let (x, y) = match (i, scale) {
                    (0..2, 2) => (40 + col * (2 * w + 32), 36 + i * 2 * h),
                    (2.., 1) => {
                        let pair = (i - 2) / rows;
                        (
                            40 + pair * (2 * w + 32) + col * w,
                            88 + 4 * h + ((i - 2) % rows) * h,
                        )
                    }
                    _ => continue,
                };
                sheet.draw_pixmap(
                    x as i32,
                    y as i32,
                    frame.pixels.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                );
            }
        }
    }
    let path = dir.join("contact-sheet.png");
    sheet.save_png(&path)?;
    println!("{}", path.display());
    Ok(())
}
