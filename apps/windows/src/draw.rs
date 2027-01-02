use crate::text::{Fonts, Line};
use crate::{BarButton, BarState, Frame, Stage, Theme};
use inflect_core::copy::{
    COPY, DOWNLOAD, MICROPHONE_ACCESS_OFF, OPEN_SETTINGS, STATUS_COPYING, STATUS_INSERTING,
    STATUS_NO_SPEECH_MODEL, STATUS_REWRITING, STATUS_TRANSCRIBING, UNDO,
    format_delivery_confirmation, learned_word,
};
use inflect_core::tokens::{ColorPair, bar, colors, layout, radius, space, type_size};
use inflect_core::{PermissionKind, RecordingTrigger};
use std::io;
use tiny_skia::{
    Color, FillRule, IntRect, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap,
    PremultipliedColorU8, Stroke, Transform,
};

const HEIGHT: f32 = bar::WINDOWS_HEIGHT;
pub(crate) const PAD: f32 = bar::WINDOWS_PAD;
const MID: f32 = HEIGHT / 2.0;
/// Between a button and the end of the bar it follows.
const BUTTON_INSET: f32 = (HEIGHT - bar::CONTROL) / 2.0;
/// The most a mode's name takes, so that a long one leaves the bar in one piece.
const MODE_WIDTH: f32 = bar::RECOVERY_WIDTH;

impl BarState {
    /// What the button in this state does. Most states have none.
    pub fn button(&self) -> Option<BarButton> {
        match self {
            // Letting go of the key ends a held recording.
            Self::Recording {
                trigger: RecordingTrigger::HandsFree,
                ..
            } => Some(BarButton::Stop),
            Self::Permission(PermissionKind::Microphone) => Some(BarButton::OpenMicrophoneSettings),
            Self::ModelMissing => Some(BarButton::GetSpeechModel),
            Self::NotPasted(_) => Some(BarButton::CopyWords),
            Self::Learned(_) => Some(BarButton::Undo),
            _ => None,
        }
    }
}

/// Rasterize at physical display scale (DPI / 96). Transparent margins contain the shadow.
pub fn draw(state: &BarState, scale: f32) -> io::Result<Frame> {
    if !(0.5..=8.0).contains(&scale) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid display scale",
        ));
    }
    let fonts = Fonts::system()?;
    Canvas::draw(&parts(state, &fonts, scale), state.button(), scale)
}

/// One thing the bar shows, from left to right.
enum Part {
    Dot,
    Waveform(Vec<f32>, ColorPair),
    Text(Line, ColorPair),
    Symbol(Symbol),
    /// The name of a key between the words of a hint.
    Key(Line),
    Stop,
    Button(Line),
}

enum Symbol {
    Check,
    Trouble,
}

impl Part {
    fn width(&self, scale: f32) -> f32 {
        match self {
            Self::Dot => bar::DOT,
            Self::Waveform(bars, _) => {
                let (stroke, step) = waveform(scale);
                step * (bars.len() - 1) as f32 + stroke
            }
            Self::Text(line, _) => line.width,
            Self::Symbol(_) => bar::SYMBOL,
            Self::Key(line) => line.width + 2.0 * space::SMALL,
            Self::Stop => bar::CONTROL,
            Self::Button(line) => line.width + 2.0 * bar::GAP,
        }
    }

    fn is_button(&self) -> bool {
        matches!(self, Self::Stop | Self::Button(_))
    }

    /// Between this part and the one after it.
    fn gap(&self, next: &Self) -> f32 {
        if matches!(self, Self::Key(_)) || matches!(next, Self::Key(_)) {
            space::SMALL
        } else {
            bar::GAP
        }
    }
}

/// The width of a bar of the waveform, and from one to the next: whole pixels, so that all look
/// the same.
fn waveform(scale: f32) -> (f32, f32) {
    let whole = |dip: f32| (dip * scale).round().max(1.0) / scale;
    (
        whole(bar::WAVEFORM_STROKE_WINDOWS),
        whole(bar::WAVEFORM_STEP),
    )
}

fn parts(state: &BarState, fonts: &Fonts, scale: f32) -> Vec<Part> {
    let label = |text: &str, room: f32| {
        Part::Text(
            Line::new(&fonts.medium, text, type_size::LABEL, room),
            colors::BAR_TEXT,
        )
    };
    let working = |text: &str| {
        let rest = Part::Waveform(
            vec![0.0; bar::WAVEFORM_WORDS_COUNT as usize],
            colors::BAR_MUTED,
        );
        let room = room_beside(&[&rest], scale);
        vec![rest, label(text, room)]
    };
    let message = |symbol: Symbol, text: &str, button: Option<&str>| {
        let mut parts = vec![Part::Symbol(symbol)];
        parts.extend(button.map(|text| {
            Part::Button(Line::new(
                &fonts.medium,
                text,
                type_size::CONTROL,
                bar::RECOVERY_WIDTH,
            ))
        }));
        let room = room_beside(&parts.iter().collect::<Vec<_>>(), scale);
        parts.insert(1, label(text, room));
        parts
    };
    match state {
        BarState::Hint(key) => vec![
            label("Hold", bar::WINDOWS_WIDTH),
            Part::Key(Line::new(
                &fonts.medium,
                key,
                type_size::CONTROL,
                bar::RECOVERY_WIDTH * 2.0,
            )),
            label("to dictate", bar::WINDOWS_WIDTH),
        ],
        BarState::Recording {
            trigger,
            seconds,
            levels,
            mode,
        } => {
            let time = format!("{}:{:02}", seconds / 60, seconds % 60);
            let mode = Line::new(&fonts.regular, mode, type_size::LABEL, MODE_WIDTH);
            let mut parts = vec![
                Part::Dot,
                Part::Waveform(levels.newest(), colors::BAR_TEXT),
                label(&time, bar::WINDOWS_WIDTH),
                Part::Text(mode, colors::BAR_MUTED),
            ];
            if *trigger == RecordingTrigger::HandsFree {
                parts.push(Part::Stop);
            }
            parts
        }
        BarState::Working(stage) => working(match stage {
            Stage::Transcribing => STATUS_TRANSCRIBING,
            Stage::Rewriting => STATUS_REWRITING,
            Stage::Inserting => STATUS_INSERTING,
            Stage::Copying => STATUS_COPYING,
        }),
        BarState::Inserted(app) => {
            let text = format_delivery_confirmation(true, app.as_deref(), None);
            message(Symbol::Check, &text, None)
        }
        BarState::Copied => {
            let text = format_delivery_confirmation(false, None, None);
            message(Symbol::Check, &text, None)
        }
        BarState::Permission(PermissionKind::Microphone) => {
            message(Symbol::Trouble, MICROPHONE_ACCESS_OFF, Some(OPEN_SETTINGS))
        }
        BarState::Permission(PermissionKind::Accessibility) => {
            message(Symbol::Trouble, "Accessibility is off", None)
        }
        BarState::Permission(PermissionKind::InputMonitoring) => {
            message(Symbol::Trouble, "Input monitoring is off", None)
        }
        BarState::ModelMissing => message(Symbol::Trouble, STATUS_NO_SPEECH_MODEL, Some(DOWNLOAD)),
        BarState::NoModel(text) => message(Symbol::Trouble, text, None),
        BarState::NotPasted(text) => message(Symbol::Trouble, text, Some(COPY)),
        BarState::Learned(word) => message(Symbol::Check, &learned_word(&word.term), Some(UNDO)),
        BarState::Notice(text) => vec![label(text, bar::WINDOWS_WIDTH - 2.0 * bar::INSET)],
        BarState::Error(message_text) => {
            let sentence = message_text.split(". ").next().unwrap_or(message_text);
            message(Symbol::Trouble, sentence, None)
        }
    }
}

/// What is left for one line of text next to `parts` in the widest bar.
fn room_beside(parts: &[&Part], scale: f32) -> f32 {
    let end = match parts.last() {
        Some(last) if last.is_button() => BUTTON_INSET,
        _ => bar::INSET,
    };
    let taken: f32 = parts.iter().map(|part| part.width(scale) + bar::GAP).sum();
    bar::WINDOWS_WIDTH - bar::INSET - end - taken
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
    // 16 px master from apps/macos/Artwork/pitch-16.svg.
    for points in [
        &[(0.0, 7.0), (4.0, 2.0), (4.0, 11.0)][..],
        &[(6.0, 5.0), (10.0, 0.0), (10.0, 11.0), (6.0, 16.0)],
        &[(12.0, 4.0), (16.0, 6.0), (16.0, 9.0), (12.0, 14.0)],
    ] {
        builder.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            builder.line_to(x, y);
        }
        builder.close();
    }
    let path = builder.finish().expect("pitch mark path");
    let mut paint = Paint::default();
    paint.set_color(color(colors::TEXT, theme));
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

fn color(pair: ColorPair, theme: Theme) -> Color {
    let (r, g, b) = pair.rgb(theme == Theme::Dark);
    Color::from_rgba8(r, g, b, 255)
}

struct Canvas {
    pixels: Pixmap,
    scale: f32,
    width: f32,
}

impl Canvas {
    fn draw(parts: &[Part], button: Option<BarButton>, scale: f32) -> io::Result<Frame> {
        let gaps: f32 = parts.windows(2).map(|pair| pair[0].gap(&pair[1])).sum();
        let shown: f32 = parts.iter().map(|part| part.width(scale)).sum();
        let end = if button.is_some() {
            BUTTON_INSET
        } else {
            bar::INSET
        };
        let px = |dip: f32| (dip * scale).round();
        let width = px(bar::INSET + shown + gaps + end) / scale;
        let pixels = Pixmap::new(
            (px(PAD) * 2.0 + px(width)) as u32,
            (px(PAD) * 2.0 + px(HEIGHT)) as u32,
        )
        .ok_or_else(|| io::Error::other("Cannot allocate the bar's surface"))?;
        let mut canvas = Self {
            pixels,
            scale,
            width,
        };
        canvas.shadow();
        canvas.surface();
        let mut x = bar::INSET;
        let mut target = None;
        for (index, part) in parts.iter().enumerate() {
            canvas.part(part, x);
            if part.is_button() {
                target = IntRect::from_xywh(
                    (px(PAD) + px(x)) as i32,
                    (px(PAD) + px(BUTTON_INSET)) as i32,
                    px(part.width(scale)) as u32,
                    px(bar::CONTROL) as u32,
                );
            }
            if let Some(next) = parts.get(index + 1) {
                x += part.width(scale) + part.gap(next);
            }
        }
        Ok(Frame {
            pixels: canvas.pixels,
            button: button.and(target),
        })
    }

    /// Black that fades with the distance from the bar's shape, a little below it.
    fn shadow(&mut self) {
        let (scale, columns) = (self.scale, self.pixels.width() as usize);
        let origin = (PAD * scale).round();
        let blur = bar::SHADOW_BLUR * scale;
        let end = MID * scale;
        let (left, right) = (origin + end, origin + self.width * scale - end);
        let middle = origin + (MID + bar::SHADOW_DROP) * scale;
        let strongest = bar::SHADOW_ALPHA * f32::from(u8::MAX);
        for (y, row) in self.pixels.pixels_mut().chunks_mut(columns).enumerate() {
            let dy = y as f32 + 0.5 - middle;
            for (x, pixel) in row.iter_mut().enumerate() {
                let x = x as f32 + 0.5;
                let dx = x - x.clamp(left, right);
                let distance = dx.hypot(dy) - end;
                let near = ((blur - distance) / (2.0 * blur)).clamp(0.0, 1.0);
                let alpha = (strongest * near * near * (3.0 - 2.0 * near)).round() as u8;
                if let Some(black) = PremultipliedColorU8::from_rgba(0, 0, 0, alpha) {
                    *pixel = black;
                }
            }
        }
    }

    fn surface(&mut self) {
        let edge = space::HAIRLINE;
        self.fill(
            rounded(0.0, 0.0, self.width, HEIGHT, radius::BAR_SURFACE),
            colors::BAR_EDGE,
        );
        self.fill(
            rounded(
                edge,
                edge,
                self.width - 2.0 * edge,
                HEIGHT - 2.0 * edge,
                radius::BAR_SURFACE_INNER,
            ),
            colors::BAR_SURFACE,
        );
    }

    fn part(&mut self, part: &Part, x: f32) {
        match part {
            Part::Dot => {
                let half = bar::DOT / 2.0;
                self.fill(
                    rounded(x, MID - half, bar::DOT, bar::DOT, half),
                    colors::BAR_RECORDING,
                );
            }
            Part::Waveform(levels, ink) => {
                let (stroke, step) = waveform(self.scale);
                let start = self.whole(x);
                let mut wave = PathBuilder::new();
                for (index, level) in levels.iter().enumerate() {
                    let height =
                        bar::WAVEFORM_MIN + (bar::WAVEFORM_MAX - bar::WAVEFORM_MIN) * level.sqrt();
                    wave.push_path(&rounded(
                        start + step * index as f32,
                        MID - height / 2.0,
                        stroke,
                        height,
                        stroke / 2.0,
                    ));
                }
                if let Some(path) = wave.finish() {
                    self.fill(path, *ink);
                }
            }
            Part::Text(line, ink) => self.text(line, x, *ink),
            Part::Symbol(symbol) => self.symbol(symbol, x),
            Part::Key(line) => {
                let (edge, height) = (space::HAIRLINE, layout::KEY_HEIGHT);
                let (top, width) = (MID - height / 2.0, part.width(self.scale));
                self.fill(
                    rounded(x, top, width, height, radius::BADGE),
                    colors::BAR_EDGE,
                );
                self.fill(
                    rounded(
                        x + edge,
                        top + edge,
                        width - 2.0 * edge,
                        height - 2.0 * edge,
                        radius::BAR_KEYCAP_INNER,
                    ),
                    colors::BAR_CONTROL,
                );
                self.text(line, x + space::SMALL, colors::BAR_TEXT);
            }
            Part::Stop => {
                self.control(x, bar::CONTROL);
                let inset = (bar::CONTROL - bar::STOP_GLYPH) / 2.0;
                self.fill(
                    rounded(
                        x + inset,
                        MID - bar::STOP_GLYPH / 2.0,
                        bar::STOP_GLYPH,
                        bar::STOP_GLYPH,
                        bar::STOP_GLYPH_RADIUS,
                    ),
                    colors::BAR_TEXT,
                );
            }
            Part::Button(line) => {
                self.control(x, part.width(self.scale));
                self.text(line, x + bar::GAP, colors::BAR_TEXT);
            }
        }
    }

    fn control(&mut self, x: f32, width: f32) {
        self.fill(
            rounded(x, BUTTON_INSET, width, bar::CONTROL, bar::CONTROL / 2.0),
            colors::BAR_CONTROL,
        );
    }

    fn text(&mut self, line: &Line, x: f32, ink: ColorPair) {
        let baseline = self.whole(MID + line.cap_height / 2.0);
        if let Some(path) = line.at(x, baseline) {
            self.fill(path, ink);
        }
    }

    fn symbol(&mut self, symbol: &Symbol, x: f32) {
        let middle = x + bar::SYMBOL / 2.0;
        let mut path = PathBuilder::new();
        let ink = match symbol {
            Symbol::Check => {
                path.move_to(middle - 5.0, MID + 0.5);
                path.line_to(middle - 1.5, MID + 4.0);
                path.line_to(middle + 5.0, MID - 4.0);
                colors::BAR_SUCCESS
            }
            Symbol::Trouble => {
                path.push_circle(middle, MID, (bar::SYMBOL - bar::SYMBOL_STROKE) / 2.0);
                path.move_to(middle, MID - 3.25);
                path.line_to(middle, MID + 0.25);
                path.move_to(middle, MID + 3.25);
                path.line_to(middle, MID + 3.3);
                colors::BAR_WARNING
            }
        };
        let mut paint = Paint::default();
        paint.set_color(color(ink, Theme::Dark));
        let stroke = Stroke {
            width: bar::SYMBOL_STROKE,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Default::default()
        };
        let transform = self.transform();
        if let Some(path) = path.finish() {
            self.pixels
                .stroke_path(&path, &paint, &stroke, transform, None);
        }
    }

    fn fill(&mut self, path: Path, ink: ColorPair) {
        let mut paint = Paint::default();
        paint.set_color(color(ink, Theme::Dark));
        let transform = self.transform();
        self.pixels
            .fill_path(&path, &paint, FillRule::Winding, transform, None);
    }

    fn transform(&self) -> Transform {
        let margin = (PAD * self.scale).round();
        Transform::from_scale(self.scale, self.scale).post_translate(margin, margin)
    }

    /// `dip` moved to the nearest whole pixel.
    fn whole(&self, dip: f32) -> f32 {
        (dip * self.scale).round() / self.scale
    }
}

fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Path {
    // How far a cubic curve's handles reach to draw a quarter of a circle.
    const HANDLE: f32 = 0.552_284_8;
    let (right, bottom, k) = (x + w, y + h, r * (1.0 - HANDLE));
    let mut path = PathBuilder::new();
    path.move_to(x + r, y);
    path.line_to(right - r, y);
    path.cubic_to(right - k, y, right, y + k, right, y + r);
    path.line_to(right, bottom - r);
    path.cubic_to(right, bottom - k, right - k, bottom, right - r, bottom);
    path.line_to(x + r, bottom);
    path.cubic_to(x + k, bottom, x, bottom - k, x, bottom - r);
    path.line_to(x, y + r);
    path.cubic_to(x, y + k, x + k, y, x + r, y);
    path.close();
    path.finish().expect("a rectangle with a size")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_run::problem_line;
    use crate::model_setup::Problem;
    use inflect_core::NotPastedReason;
    use inflect_core::copy::{
        DICTATION_KEPT, DICTATION_LOST, DICTATION_LOST_HISTORY_OFF, MIC_BUSY, MIC_CHANGED,
        MIC_CHOSEN_GONE, MIC_DISCONNECTED, MIC_FAILED, MIC_NONE, MODEL_NOT_CHOSEN,
        MODEL_SPEECH_CHECKING, MODEL_SPEECH_CONNECTING, SPEECH_MODEL_NOT_LOADED,
        SPEECH_MODEL_NOT_LOADED_KEPT, model_speech_downloading, not_pasted_line,
    };
    use inflect_models::SpaceShort;

    // Failure mode: the bar cuts off the part that says what is wrong.
    #[test]
    fn what_stops_a_first_dictation_fits_the_bar() {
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
        ];
        let mut states = vec![
            (
                BarState::Permission(PermissionKind::Microphone),
                MICROPHONE_ACCESS_OFF.to_owned(),
            ),
            (BarState::ModelMissing, STATUS_NO_SPEECH_MODEL.to_owned()),
            {
                let line = not_pasted_line(NotPastedReason::DeliveryFailed, None, false);
                (BarState::NotPasted(line.clone()), line)
            },
        ];
        for text in fixed.into_iter().chain(problems.iter().map(String::as_str)) {
            let sentence = text.split(". ").next().unwrap();
            states.push((BarState::Error(text.to_owned()), sentence.to_owned()));
        }
        for text in [
            MODEL_SPEECH_CHECKING,
            MODEL_SPEECH_CONNECTING,
            &model_speech_downloading(99),
        ] {
            states.push((BarState::Notice(text.to_owned()), text.to_owned()));
        }
        let fonts = Fonts::system().unwrap();
        for (state, words) in states {
            let whole = Line::new(&fonts.medium, &words, type_size::LABEL, f32::MAX).width;
            let shown = parts(&state, &fonts, 1.0);
            let shown = shown.iter().find_map(|part| match part {
                Part::Text(line, _) => Some(line.width),
                _ => None,
            });
            assert_eq!(shown, Some(whole), "{words:?} is cut");
        }
    }
}
