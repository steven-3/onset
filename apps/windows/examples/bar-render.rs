//! Pictures of the recording bar in every state, at 100%, 150% and 200%, and of the tray icon.
use inflect_core::copy::{MODEL_NOT_CHOSEN, MODEL_SPEECH_CONNECTING, model_speech_downloading};
use inflect_core::tokens::{bar, colors, space};
use inflect_windows::{
    BarState, Levels, PermissionKind, RecordingTrigger, Stage, Theme, draw, draw_pitch_icon,
};
use std::error::Error;
use std::path::Path;
use tiny_skia::{Color, Pixmap, PixmapPaint, Transform};

const SPEECH: [f32; 33] = [
    0.00, 0.01, 0.04, 0.14, 0.09, 0.38, 0.74, 0.21, 0.06, 0.03, 0.00, 0.03, 0.11, 0.35, 0.91, 0.56,
    0.15, 0.27, 0.07, 0.01, 0.0, 0.03, 0.17, 0.09, 0.38, 0.69, 0.24, 0.1, 0.02, 0.01, 0.0, 0.04,
    0.01,
];

fn recording(trigger: RecordingTrigger, seconds: u32, samples: &[f32], mode: &str) -> BarState {
    let mut levels = Levels::default();
    for &sample in samples {
        levels.push(sample);
    }
    BarState::Recording {
        trigger,
        seconds,
        levels,
        mode: mode.to_owned(),
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    use BarState::*;
    use RecordingTrigger::*;
    let states = [
        ("listening", recording(Hold, 7, &SPEECH, "Prompt")),
        ("listening-silence", recording(Hold, 0, &[], "Clean")),
        (
            "listening-loud",
            recording(Hold, 754, &[1.0; 33], "Professional"),
        ),
        ("hands-free", recording(HandsFree, 72, &SPEECH, "Prompt")),
        (
            "hands-free-long-name",
            recording(HandsFree, 3661, &SPEECH, "Letters to the housing office"),
        ),
        ("hint", Hint("Right Ctrl".into())),
        ("transcribing", Working(Stage::Transcribing)),
        ("rewriting", Working(Stage::Rewriting)),
        ("inserting", Working(Stage::Inserting)),
        ("copying", Working(Stage::Copying)),
        ("inserted-app", Inserted(Some("Notepad".into()))),
        ("inserted", Inserted(None)),
        ("copied", Copied),
        ("microphone-off", Permission(PermissionKind::Microphone)),
        ("model-missing", ModelMissing),
        ("not-pasted", NotPasted("Not pasted".into())),
        (
            "learned",
            Learned(inflect_core::LearnedWord {
                entry_id: inflect_core::VocabId::new("1"),
                term: "Kaitlyn".into(),
                heard: "Katelyn".into(),
                created: true,
            }),
        ),
        ("model-not-chosen", NoModel(MODEL_NOT_CHOSEN.into())),
        (
            "error",
            Error("The microphone was disconnected. Connect it, then try again.".into()),
        ),
        ("getting-model", Notice(MODEL_SPEECH_CONNECTING.into())),
        ("downloading", Notice(model_speech_downloading(42))),
    ];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/onset-windows/bar");
    std::fs::create_dir_all(&dir)?;
    let dir = dir.canonicalize()?;
    for (theme, name) in [(Theme::Light, "light"), (Theme::Dark, "dark")] {
        let mut on_taskbar = Pixmap::new(220, 80).ok_or("no taskbar picture")?;
        on_taskbar.fill(backdrop(theme));
        let mut x = 16;
        for size in [16, 20, 24, 32, 48] {
            let icon = draw_pitch_icon(size, theme)?;
            place(&mut on_taskbar, &icon, x, (80 - size as i32) / 2);
            x += size as i32 + 12;
        }
        on_taskbar.save_png(dir.join(format!("tray-icon-{name}.png")))?;
    }
    for scale in [1.0_f32, 1.5, 2.0] {
        let px = |dip: f32| (dip * scale) as u32;
        let gap = px(space::GAP);
        let column = px(bar::WINDOWS_WIDTH + 2.0 * bar::WINDOWS_PAD);
        let row = px(bar::WINDOWS_HEIGHT + 2.0 * bar::WINDOWS_PAD);
        let width = 2 * column + 3 * gap;
        let height = states.len() as u32 * row + 2 * gap;
        let mut sheet = Pixmap::new(width, height).ok_or("no sheet")?;
        for (side, theme) in [Theme::Light, Theme::Dark].into_iter().enumerate() {
            let left = side as u32 * width / 2;
            let half =
                tiny_skia::Rect::from_xywh(left as f32, 0.0, width as f32 / 2.0, height as f32)
                    .ok_or("no half")?;
            let mut paint = tiny_skia::Paint::default();
            paint.set_color(backdrop(theme));
            sheet.fill_rect(half, &paint, Transform::identity(), None);
        }
        for (index, (name, state)) in states.iter().enumerate() {
            let frame = draw(state, scale)?.pixels;
            frame.save_png(dir.join(format!("{name}@{scale}x.png")))?;
            for side in 0..2 {
                let middle = side * width / 2 + width / 4;
                let x = (middle - frame.width() / 2) as i32;
                place(&mut sheet, &frame, x, (gap + index as u32 * row) as i32);
            }
        }
        let path = dir.join(format!("every-state@{scale}x.png"));
        sheet.save_png(&path)?;
        println!("{}", path.display());
    }
    Ok(())
}

fn backdrop(theme: Theme) -> Color {
    let (r, g, b) = colors::DESKTOP.rgb(theme == Theme::Dark);
    Color::from_rgba8(r, g, b, 255)
}

fn place(on: &mut Pixmap, picture: &Pixmap, x: i32, y: i32) {
    on.draw_pixmap(
        x,
        y,
        picture.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}
