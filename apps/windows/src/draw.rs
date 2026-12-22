use crate::text::{Line, system_font};
use crate::tray_model::MICROPHONE_OFF;
use crate::{BarState, Frame, Levels, PermissionKind, RecordingTrigger, Stage, Theme};
use std::io;
use tiny_skia::{
    Color, FillRule, IntRect, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke,
    Transform,
};

const WIDTH: f32 = 320.0;
const HEIGHT: f32 = 48.0;
pub(crate) const PAD: f32 = 16.0;
const MID: f32 = HEIGHT / 2.0;
const STOP: f32 = 32.0;
const STOP_X: f32 = WIDTH - 8.0 - STOP;

fn rgb(hex: u32) -> Color {
    Color::from_rgba8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255)
}

struct Palette {
    surface: Color,
    edge: Color,
    text: Color,
    muted: Color,
    inset: Color,
    stop: Color,
    on_stop: Color,
}

impl Theme {
    fn palette(self) -> Palette {
        match self {
            Theme::Light => Palette {
                surface: rgb(0xfaf9f6),
                edge: rgb(0xd6d4ce),
                text: rgb(0x262521),
                muted: rgb(0x5f5b55),
                inset: rgb(0xefede9),
                stop: rgb(0xd6cbed),
                on_stop: rgb(0x413454),
            },
            Theme::Dark => Palette {
                surface: rgb(0x292826),
                edge: rgb(0x494744),
                text: rgb(0xf5f3ef),
                muted: rgb(0xbfbab2),
                inset: rgb(0x363532),
                stop: rgb(0xbeb1db),
                on_stop: rgb(0x272237),
            },
        }
    }
}

/// Rasterize at physical display scale (DPI / 96). Transparent margins contain the shadow.
pub fn draw(state: &BarState, theme: Theme, scale: f32) -> io::Result<Frame> {
    if !(0.5..=8.0).contains(&scale) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid display scale",
        ));
    }
    let px = |dip: f32| (dip * scale).round() as u32;
    let mut bar = Bar {
        pixels: Pixmap::new(px(WIDTH + PAD * 2.0), px(HEIGHT + PAD * 2.0)).unwrap(),
        transform: Transform::from_scale(scale, scale).pre_translate(PAD, PAD),
        ink: theme.palette(),
        font: system_font()?,
    };
    bar.surface();
    let mut stop = None;
    match state {
        BarState::Hint(key) => bar.hint(key),
        BarState::Recording {
            trigger,
            seconds,
            levels,
        } => {
            bar.recording(*trigger, *seconds, levels);
            stop = IntRect::from_xywh(
                px(PAD + STOP_X) as i32,
                px(PAD + 8.0) as i32,
                px(STOP),
                px(STOP),
            );
        }
        BarState::Working(stage) => bar.message(
            Icon::Pitch,
            match stage {
                Stage::Transcribing => "Transcribing…",
                Stage::Rewriting => "Rewriting…",
                Stage::Inserting => "Inserting…",
                Stage::Copying => "Copying…",
            },
        ),
        BarState::Inserted(Some(app)) => bar.message(Icon::Check, &format!("Inserted in {app}")),
        BarState::Inserted(None) => bar.message(Icon::Check, "Text inserted"),
        BarState::Copied => bar.message(Icon::Copy, "Copied to clipboard"),
        BarState::Permission(kind) => bar.message(
            Icon::Alert,
            match kind {
                PermissionKind::Microphone => MICROPHONE_OFF,
                PermissionKind::Accessibility => "Accessibility is off",
                PermissionKind::InputMonitoring => "Input monitoring is off",
            },
        ),
        BarState::NoModel(text) => bar.message(Icon::Alert, text),
        BarState::Notice(text) => bar.message(Icon::Pitch, text),
        BarState::Error(message) => {
            let summary = message.split(". ").next().unwrap_or(message);
            bar.message(Icon::Alert, summary);
        }
    }
    Ok(Frame {
        pixels: bar.pixels,
        stop,
    })
}

/// Rasterize the Pitch mark at `size × size` pixels for the tray icon.
pub fn draw_pitch_icon(size: u32, theme: Theme) -> io::Result<Pixmap> {
    if !(16..=256).contains(&size) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid icon size",
        ));
    }
    let mut pixels = Pixmap::new(size, size).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "Cannot allocate icon surface")
    })?;
    let mut builder = PathBuilder::new();
    push_pitch_mark(&mut builder, 0.0, 0.0);
    let path = builder.finish().expect("pitch mark path");
    let mut paint = Paint::default();
    paint.set_color(theme.palette().text);
    let scale = size as f32 / 16.0;
    pixels.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::from_scale(scale, scale),
        None,
    );
    Ok(pixels)
}

fn push_pitch_mark(p: &mut PathBuilder, x: f32, y: f32) {
    // 16 px master from apps/macos/Artwork/pitch-16.svg.
    for points in [
        &[(0, 7), (4, 2), (4, 11)][..],
        &[(6, 5), (10, 0), (10, 11), (6, 16)],
        &[(12, 4), (16, 6), (16, 9), (12, 14)],
    ] {
        let (a, b) = points[0];
        p.move_to(x + a as f32, y + b as f32);
        for &(a, b) in &points[1..] {
            p.line_to(x + a as f32, y + b as f32);
        }
        p.close();
    }
}

struct Bar {
    pixels: Pixmap,
    transform: Transform,
    ink: Palette,
    font: ttf_parser::Face<'static>,
}

enum Icon {
    Pitch,
    Lock,
    Check,
    Copy,
    Alert,
}

impl Bar {
    fn surface(&mut self) {
        for i in 1..=11 {
            let d = i as f32;
            let alpha = (5.0 * (1.0 - d / 12.0)).round() as u8;
            self.fill(
                rounded(-d, 2.0 - d, WIDTH + 2.0 * d, HEIGHT + 2.0 * d, 11.0 + d),
                Color::from_rgba8(27, 23, 18, alpha),
            );
        }
        self.fill(rounded(0.0, 0.0, WIDTH, HEIGHT, 11.0), self.ink.edge);
        self.fill(
            rounded(1.0, 1.0, WIDTH - 2.0, HEIGHT - 2.0, 10.0),
            self.ink.surface,
        );
    }

    fn recording(&mut self, trigger: RecordingTrigger, seconds: u32, levels: &Levels) {
        self.icon(
            match trigger {
                RecordingTrigger::Hold => Icon::Pitch,
                RecordingTrigger::HandsFree => Icon::Lock,
            },
            16.0,
        );
        let time = format!("{:02}:{:02}", seconds / 60, seconds % 60);
        let timer = Line::new(&self.font, &time, 14.0, 108.0);
        let left = STOP_X - 14.0 - timer.width.max(40.0);
        self.label(timer, (left + STOP_X - 14.0) / 2.0, self.ink.text);
        let count = (((left - 60.0) / 5.0) as usize).min(Levels::COUNT);
        if levels.0.is_empty() {
            self.label(
                Line::new(&self.font, "Listening…", 14.0, left - 56.0),
                (left + 32.0) / 2.0,
                self.ink.muted,
            );
        } else {
            let mut wave = PathBuilder::new();
            for i in 0..count {
                let x = 48.5 + 5.0 * i as f32;
                let level = levels
                    .0
                    .iter()
                    .rev()
                    .nth(count - 1 - i)
                    .copied()
                    .unwrap_or(0.0);
                let half = 0.1 + 11.9 * level.sqrt();
                wave.move_to(x, MID - half);
                wave.line_to(x, MID + half);
            }
            self.stroke(wave.finish().unwrap(), self.ink.text, 2.6);
        }
        self.fill(rounded(STOP_X, 8.0, STOP, STOP, 8.0), self.ink.stop);
        self.fill(
            rounded(STOP_X + 10.0, MID - 6.0, 12.0, 12.0, 2.0),
            self.ink.on_stop,
        );
    }

    fn hint(&mut self, key: &str) {
        let prefix = Line::new(&self.font, "Hold", 14.0, 50.0);
        let suffix = Line::new(&self.font, "to talk", 14.0, 60.0);
        let label = Line::new(&self.font, key, 13.0, 170.0);
        let width = label.width + 20.0;
        let x = ((WIDTH - width + prefix.width - suffix.width) / 2.0).round();
        let before = x - 8.0 - prefix.width / 2.0;
        let after = x + width + 8.0 + suffix.width / 2.0;
        self.label(prefix, before, self.ink.text);
        self.fill(rounded(x, 11.0, width, 26.0, 5.0), self.ink.edge);
        self.fill(
            rounded(x + 1.0, 12.0, width - 2.0, 23.0, 4.0),
            self.ink.inset,
        );
        self.label(label, x + width / 2.0, self.ink.text);
        self.label(suffix, after, self.ink.text);
    }

    fn message(&mut self, icon: Icon, text: &str) {
        let line = Line::new(&self.font, text, 14.0, WIDTH - 60.0);
        self.icon(icon, ((WIDTH - line.width - 24.0) / 2.0).round());
        self.label(line, WIDTH / 2.0 + 12.0, self.ink.text);
    }

    fn label(&mut self, line: Line, center: f32, color: Color) {
        let x = center - line.width / 2.0;
        if let Some(path) = line.at(x, MID + 5.0) {
            self.fill(path, color);
        }
    }

    fn icon(&mut self, icon: Icon, x: f32) {
        let mut p = PathBuilder::new();
        match icon {
            Icon::Pitch => {
                push_pitch_mark(&mut p, x, 16.0);
                self.fill(p.finish().unwrap(), self.ink.muted);
                return;
            }
            Icon::Lock => {
                p.move_to(x + 4.5, 23.0);
                p.line_to(x + 4.5, 20.5);
                p.cubic_to(x + 4.5, 15.8, x + 11.5, 15.8, x + 11.5, 20.5);
                p.line_to(x + 11.5, 23.0);
                p.push_path(&rounded(x + 2.5, 23.0, 11.0, 8.0, 2.0));
                p.move_to(x + 8.0, 26.0);
                p.line_to(x + 8.0, 28.0);
            }
            Icon::Check => {
                p.move_to(x + 2.0, MID);
                p.line_to(x + 6.0, MID + 4.0);
                p.line_to(x + 14.0, MID - 4.0);
            }
            Icon::Copy => {
                p.push_path(&rounded(x + 5.5, 20.5, 9.0, 10.5, 2.0));
                p.move_to(x + 2.0, 27.0);
                p.line_to(x + 2.0, 19.0);
                p.quad_to(x + 2.0, 17.0, x + 4.0, 17.0);
                p.line_to(x + 10.0, 17.0);
            }
            Icon::Alert => {
                p.push_circle(x + 8.0, MID, 7.0);
                p.move_to(x + 8.0, MID - 3.0);
                p.line_to(x + 8.0, MID + 0.4);
                p.move_to(x + 8.0, MID + 3.0);
                p.line_to(x + 8.0, MID + 3.1);
            }
        }
        self.stroke(p.finish().unwrap(), self.ink.muted, 1.6);
    }

    fn fill(&mut self, path: Path, color: Color) {
        let mut paint = Paint::default();
        paint.set_color(color);
        self.pixels
            .fill_path(&path, &paint, FillRule::Winding, self.transform, None);
    }

    fn stroke(&mut self, path: Path, color: Color, width: f32) {
        let mut paint = Paint::default();
        paint.set_color(color);
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        self.pixels
            .stroke_path(&path, &paint, &stroke, self.transform, None);
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    let mut path = PathBuilder::new();
    let (right, bottom) = (x + w, y + h);
    path.move_to(x + r, y);
    path.line_to(right - r, y);
    path.quad_to(right, y, right, y + r);
    path.line_to(right, bottom - r);
    path.quad_to(right, bottom, right - r, bottom);
    path.line_to(x + r, bottom);
    path.quad_to(x, bottom, x, bottom - r);
    path.line_to(x, y + r);
    path.quad_to(x, y, x + r, y);
    path.close();
    path.finish().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_run::problem_line;
    use crate::model_setup::Problem;
    use inflect_core::copy::{
        DICTATION_KEPT, DICTATION_LOST, DICTATION_LOST_HISTORY_OFF, MIC_BUSY, MIC_CHANGED,
        MIC_CHOSEN_GONE, MIC_DISCONNECTED, MIC_FAILED, MIC_NONE, MODEL_NOT_CHOSEN,
        MODEL_SPEECH_CHECKING, MODEL_SPEECH_CONNECTING, SPEECH_MODEL_NOT_LOADED,
        SPEECH_MODEL_NOT_LOADED_KEPT, model_speech_downloading,
    };

    use inflect_models::SpaceShort;

    // Failure mode: the bar cuts off the part that says what is wrong.
    #[test]
    fn what_stops_a_first_dictation_fits_the_bar() {
        let font = system_font().unwrap();
        let downloading = model_speech_downloading(99);
        let problems = [
            Problem::Unreachable,
            Problem::Interrupted,
            Problem::NotTrusted,
            Problem::Refused,
            Problem::DoesNotLoad,
            Problem::Damaged,
            Problem::NoSpace(SpaceShort {
                needed: 544_000_000,
                free: 120_000_000,
            }),
            Problem::Other,
        ]
        .map(problem_line);
        let fixed = [
            crate::presenter::NO_SPEECH_MODEL,
            MICROPHONE_OFF,
            MIC_NONE,
            MIC_CHOSEN_GONE,
            MIC_DISCONNECTED,
            MIC_CHANGED,
            MIC_BUSY,
            MIC_FAILED,
            DICTATION_KEPT,
            DICTATION_LOST,
            DICTATION_LOST_HISTORY_OFF,
            SPEECH_MODEL_NOT_LOADED,
            SPEECH_MODEL_NOT_LOADED_KEPT,
            MODEL_NOT_CHOSEN,
            MODEL_SPEECH_CHECKING,
            MODEL_SPEECH_CONNECTING,
            &downloading,
        ];
        for text in fixed.into_iter().chain(problems.iter().map(String::as_str)) {
            let shown = text.split(". ").next().unwrap();
            let width = Line::new(&font, shown, 14.0, 10_000.0).width;
            assert!(width <= WIDTH - 60.0, "{shown:?} is {width} wide");
        }
    }
}
