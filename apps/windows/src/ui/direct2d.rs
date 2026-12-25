//! Draws a page with Direct2D and sets its words with DirectWrite.

use super::canvas::{Canvas, Color, Measure, Picture, Rect, Type};
use super::icons::{Icon, STROKE, Step};
use super::kept_texts::{KeptTexts, TextKey};
use std::collections::HashMap;
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES,
    D2D1_CAP_STYLE_ROUND, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1PathGeometry,
    ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_METRICS, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_LINE_METRICS,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory,
    IDWriteFactory, IDWriteFontCollection, IDWriteInlineObject, IDWriteTextFormat,
    IDWriteTextLayout, IDWriteTextLayout1,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R8G8B8A8_UNORM;
use windows::core::{BOOL, HSTRING, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// The fonts of the interface, best first. Windows 11 has the first two. The last two are for
/// Wine, which has no Segoe UI.
const TITLE_FONTS: [&str; 4] = ["Segoe UI Variable Display", "Segoe UI", "Tahoma", "Arial"];
const TEXT_FONTS: [&str; 4] = ["Segoe UI Variable Text", "Segoe UI", "Tahoma", "Arial"];

/// `…`
const ELLIPSIS: u16 = 0x2026;

/// What lives as long as the connection to the screen does.
struct Target {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    pictures: HashMap<u64, ID2D1Bitmap>,
}

pub struct Direct2d {
    hwnd: HWND,
    factory: ID2D1Factory,
    write: IDWriteFactory,
    fonts: IDWriteFontCollection,
    round: ID2D1StrokeStyle,
    icons: HashMap<Icon, (ID2D1PathGeometry, f32, bool)>,
    formats: HashMap<Type, (IDWriteTextFormat, IDWriteInlineObject)>,
    texts: KeptTexts<IDWriteTextLayout>,
    target: Option<Target>,
    size: (u32, u32),
    scale: f32,
    text_scale: f32,
    /// How many texts were set in their font.
    #[cfg(test)]
    set: usize,
}

impl Direct2d {
    pub fn new(hwnd: HWND, size: (u32, u32), scale: f32, text_scale: f32) -> Result<Self> {
        // SAFETY: Creates the two factories, which this thread alone uses.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut fonts = None;
            write.GetSystemFontCollection(&mut fonts, false)?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            Ok(Self {
                hwnd,
                factory,
                write,
                fonts: fonts.ok_or_else(windows::core::Error::empty)?,
                round,
                icons: HashMap::new(),
                formats: HashMap::new(),
                texts: KeptTexts::new(),
                target: None,
                size,
                scale,
                text_scale,
                #[cfg(test)]
                set: 0,
            })
        }
    }

    /// The family the words of the window are set in, for the text fields, which Windows draws.
    pub fn text_font(&self) -> &'static str {
        self.family(Type::Help)
    }

    fn family(&self, role: Type) -> &'static str {
        let families = match role {
            Type::PageTitle => TITLE_FONTS,
            _ => TEXT_FONTS,
        };
        let has = |family: &str| {
            let (mut at, mut found) = (0, BOOL(0));
            // SAFETY: Both results are valid places to write to.
            unsafe {
                self.fonts
                    .FindFamilyName(&HSTRING::from(family), &mut at, &mut found)
            }
            .is_ok_and(|()| found.as_bool())
        };
        families
            .into_iter()
            .find(|family| has(family))
            .unwrap_or(families[1])
    }

    pub fn resize(&mut self, size: (u32, u32), scale: f32, text_scale: f32) {
        if (scale, text_scale) != (self.scale, self.text_scale) {
            self.texts.clear();
            self.formats.clear();
        }
        self.size = size;
        self.scale = scale;
        self.text_scale = text_scale;
        if let Some(Target { target, .. }) = &self.target {
            let pixels = D2D_SIZE_U {
                width: size.0,
                height: size.1,
            };
            // SAFETY: The target is alive. One that cannot be resized is made anew.
            let resized = unsafe {
                target.SetDpi(96.0 * scale, 96.0 * scale);
                target.Resize(&pixels)
            };
            if resized.is_err() {
                self.target = None;
            }
        }
    }

    /// Runs `draw` on the window. The connection to the screen can be lost, such as when a
    /// graphics driver is replaced. Then this returns `false`, and drawing again makes a new one.
    pub fn frame(&mut self, draw: impl FnOnce(&mut Self)) -> Result<bool> {
        if self.target.is_none() {
            self.target = Some(self.connect()?);
        }
        let Some(target) = self.target.as_ref().map(|it| it.target.clone()) else {
            return Ok(false);
        };
        // SAFETY: Everything drawn on `target` comes from it or from its factory.
        let ended = unsafe {
            target.BeginDraw();
            target.SetTransform(&Matrix3x2::identity());
            draw(self);
            target.EndDraw(None, None)
        };
        self.texts.end_frame();
        match ended {
            Ok(()) => Ok(true),
            Err(err) if err.code() == D2DERR_RECREATE_TARGET => {
                self.target = None;
                Ok(false)
            }
            Err(err) => {
                self.target = None;
                Err(err)
            }
        }
    }

    fn connect(&self) -> Result<Target> {
        let place = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: self.hwnd,
            pixelSize: D2D_SIZE_U {
                width: self.size.0,
                height: self.size.1,
            },
            ..Default::default()
        };
        // SAFETY: `hwnd` is the window of this thread.
        unsafe {
            let target = self
                .factory
                .CreateHwndRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES::default(), &place)?;
            target.SetDpi(96.0 * self.scale, 96.0 * self.scale);
            let brush = target.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            Ok(Target {
                target,
                brush,
                pictures: HashMap::new(),
            })
        }
    }

    fn with(
        &mut self,
        color: Color,
        draw: impl FnOnce(&ID2D1HwndRenderTarget, &ID2D1SolidColorBrush),
    ) {
        if let Some(Target { target, brush, .. }) = &self.target {
            // SAFETY: The brush belongs to this target.
            unsafe {
                brush.SetColor(&D2D1_COLOR_F {
                    r: color.r,
                    g: color.g,
                    b: color.b,
                    a: color.a,
                });
            }
            draw(target, brush);
        }
    }

    fn format(&mut self, role: Type) -> Result<(IDWriteTextFormat, IDWriteInlineObject)> {
        if let Some(format) = self.formats.get(&role) {
            return Ok(format.clone());
        }
        let family = HSTRING::from(self.family(role));
        let weight = DWRITE_FONT_WEIGHT(i32::from(role.weight()));
        let (size, line) = (role.size() * self.text_scale, role.line() * self.text_scale);
        // SAFETY: Every pointer is to a value on this stack.
        let made = unsafe {
            let format = self.write.CreateTextFormat(
                &family,
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?;
            // The letters stand in the middle of their line.
            let mut metrics = DWRITE_FONT_METRICS::default();
            let (mut at, mut found) = (0, BOOL(0));
            self.fonts.FindFamilyName(&family, &mut at, &mut found)?;
            self.fonts
                .GetFontFamily(if found.as_bool() { at } else { 0 })?
                .GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?
                .GetMetrics(&mut metrics);
            let em = size / f32::from(metrics.designUnitsPerEm.max(1));
            let (up, down) = (
                f32::from(metrics.ascent) * em,
                f32::from(metrics.descent) * em,
            );
            format.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                line,
                (line - up - down) / 2.0 + up,
            )?;
            let dots = self.write.CreateEllipsisTrimmingSign(&format)?;
            (format, dots)
        };
        self.formats.insert(role, made.clone());
        Ok(made)
    }

    /// The page was laid out. What it did not need can go.
    pub fn end_layout(&mut self) {
        self.texts.end_layout();
    }

    fn size(
        &mut self,
        words: &str,
        role: Type,
        width: f32,
        lines: Option<u32>,
    ) -> Result<(f32, f32)> {
        let key = TextKey::new(words, role, width, lines);
        if let Some(size) = self.texts.size(&key) {
            return Ok(size);
        }
        let (text, size) = self.set(words, role, width, lines)?;
        self.texts.measured(key, size, text);
        Ok(size)
    }

    fn text(
        &mut self,
        words: &str,
        role: Type,
        width: f32,
        lines: Option<u32>,
    ) -> Result<IDWriteTextLayout> {
        let key = TextKey::new(words, role, width, lines);
        if let Some(text) = self.texts.text(&key) {
            return Ok(text);
        }
        let (text, _) = self.set(words, role, width, lines)?;
        self.texts.drawn(key, text.clone());
        Ok(text)
    }

    /// Sets words in their font, and says how much room they take.
    fn set(
        &mut self,
        words: &str,
        role: Type,
        width: f32,
        lines: Option<u32>,
    ) -> Result<(IDWriteTextLayout, (f32, f32))> {
        #[cfg(test)]
        {
            self.set += 1;
        }
        let (format, dots) = self.format(role)?;
        let text_scale = self.text_scale;
        let set = |words: &[u16]| -> Result<IDWriteTextLayout> {
            // SAFETY: `words` lives through the call, which copies it.
            unsafe {
                let layout = self
                    .write
                    .CreateTextLayout(words, &format, width, f32::MAX)?;
                let all = DWRITE_TEXT_RANGE {
                    startPosition: 0,
                    length: words.len() as u32,
                };
                if role.tracking() != 0.0
                    && let Ok(layout) = layout.cast::<IDWriteTextLayout1>()
                {
                    layout.SetCharacterSpacing(0.0, role.tracking() * text_scale, 0.0, all)?;
                }
                if lines == Some(1) {
                    layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    let cut = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    };
                    layout.SetTrimming(&cut, &dots)?;
                }
                Ok(layout)
            }
        };
        let mut units: Vec<u16> = match lines {
            // One line stays one, whatever is in it.
            Some(1) => words.replace(['\r', '\n'], " ").encode_utf16().collect(),
            _ => words.encode_utf16().collect(),
        };
        let mut layout = set(&units)?;
        let mut metrics = text_metrics(&layout)?;
        if let Some(most) = lines
            && metrics.lineCount > most
        {
            units.truncate(units_in_lines(&layout, most as usize)?);
            loop {
                while units.last().is_some_and(|&unit| {
                    // A space, a line break, or the first half of a letter outside the 16 bits.
                    unit <= u16::from(b' ') || (0xD800..0xDC00).contains(&unit)
                }) {
                    units.pop();
                }
                units.push(ELLIPSIS);
                layout = set(&units)?;
                metrics = text_metrics(&layout)?;
                units.pop();
                if metrics.lineCount <= most || units.pop().is_none() {
                    break;
                }
            }
        }
        // Up to a whole pixel, so that drawing it in this width does not wrap it again.
        let size = (
            (metrics.widthIncludingTrailingWhitespace.ceil()).min(width),
            metrics.lineCount.max(1) as f32 * role.line() * text_scale,
        );
        Ok((layout, size))
    }

    fn geometry(&mut self, icon: Icon) -> Result<(ID2D1PathGeometry, f32, bool)> {
        if let Some(known) = self.icons.get(&icon) {
            return Ok(known.clone());
        }
        let shape = icon.shape();
        let at = |x, y| Vector2 { X: x, Y: y };
        // SAFETY: The sink is opened, filled and closed here.
        let made = unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            let mut open = false;
            for step in shape.steps {
                match step {
                    Step::Move(x, y) => {
                        if std::mem::replace(&mut open, true) {
                            sink.EndFigure(D2D1_FIGURE_END_OPEN);
                        }
                        sink.BeginFigure(at(x, y), D2D1_FIGURE_BEGIN_FILLED);
                    }
                    Step::Line(x, y) => sink.AddLine(at(x, y)),
                    Step::Curve(ax, ay, bx, by, x, y) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: at(ax, ay),
                        point2: at(bx, by),
                        point3: at(x, y),
                    }),
                    Step::Close => {
                        open = false;
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    }
                }
            }
            if open {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
            sink.Close()?;
            (path, shape.side, shape.solid)
        };
        self.icons.insert(icon, made.clone());
        Ok(made)
    }
}

fn text_metrics(layout: &IDWriteTextLayout) -> Result<DWRITE_TEXT_METRICS> {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: `metrics` is a valid place to write to.
    unsafe { layout.GetMetrics(&mut metrics)? };
    Ok(metrics)
}

/// How many UTF-16 units the first `most` lines hold.
fn units_in_lines(layout: &IDWriteTextLayout, most: usize) -> Result<usize> {
    let mut count = 0;
    // SAFETY: The first call only counts the lines, the second has room for all of them.
    let lines = unsafe {
        let _ = layout.GetLineMetrics(None, &mut count);
        let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
        layout.GetLineMetrics(Some(&mut lines), &mut count)?;
        lines
    };
    Ok(lines
        .iter()
        .take(most)
        .map(|line| line.length as usize)
        .sum())
}

fn rect_of(rect: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

fn rounded(rect: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    let radius = radius.min(rect.w / 2.0).min(rect.h / 2.0).max(0.0);
    D2D1_ROUNDED_RECT {
        rect: rect_of(rect),
        radiusX: radius,
        radiusY: radius,
    }
}

impl Measure for Direct2d {
    fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32) {
        self.size(words, role, width, lines)
            .unwrap_or((0.0, role.line()))
    }
}

// SAFETY, for every call below: the target, the brush and what they draw belong together, and the
// calls happen between `BeginDraw` and `EndDraw` in `frame`.
impl Canvas for Direct2d {
    fn scale(&self) -> f32 {
        self.scale
    }

    fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        self.with(color, |target, brush| unsafe {
            if radius > 0.0 {
                target.FillRoundedRectangle(&rounded(rect, radius), brush);
            } else {
                target.FillRectangle(&rect_of(rect), brush);
            }
        });
    }

    fn edge(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        // A whole number of pixels of the screen, so that the line stays sharp.
        let width = (width * self.scale).round().max(1.0) / self.scale;
        let shape = rounded(rect.inset(width / 2.0), radius - width / 2.0);
        self.with(color, |target, brush| unsafe {
            target.DrawRoundedRectangle(&shape, brush, width, None);
        });
    }

    fn write(&mut self, rect: Rect, words: &str, role: Type, lines: Option<u32>, color: Color) {
        let Ok(layout) = self.text(words, role, rect.w, lines) else {
            return;
        };
        let at = Vector2 {
            X: rect.x,
            Y: rect.y,
        };
        self.with(color, |target, brush| unsafe {
            target.DrawTextLayout(at, &layout, brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        });
    }

    fn icon(&mut self, rect: Rect, icon: Icon, color: Color) {
        let Ok((path, side, solid)) = self.geometry(icon) else {
            return;
        };
        let round = self.round.clone();
        let factor = rect.w / side;
        self.with(color, |target, brush| unsafe {
            let mut before = Matrix3x2::default();
            target.GetTransform(&mut before);
            let place =
                Matrix3x2::scale(factor, factor) * Matrix3x2::translation(rect.x, rect.y) * before;
            target.SetTransform(&place);
            if solid {
                target.FillGeometry(&path, brush, None);
            } else {
                target.DrawGeometry(&path, brush, STROKE, &round);
            }
            target.SetTransform(&before);
        });
    }

    fn picture(&mut self, rect: Rect, picture: &Picture, alpha: f32) {
        let Some(target) = &mut self.target else {
            return;
        };
        if !target.pictures.contains_key(&picture.key) {
            let size = D2D_SIZE_U {
                width: picture.width,
                height: picture.height,
            };
            let kind = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            debug_assert_eq!(
                picture.rgba.len(),
                (picture.width * picture.height * 4) as usize
            );
            let made = unsafe {
                target.target.CreateBitmap(
                    size,
                    Some(picture.rgba.as_ptr().cast()),
                    picture.width * 4,
                    &kind,
                )
            };
            let Ok(made) = made else {
                return;
            };
            target.pictures.insert(picture.key, made);
        }
        let bitmap = &target.pictures[&picture.key];
        unsafe {
            target.target.DrawBitmap(
                bitmap,
                Some(&rect_of(rect)),
                alpha,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    fn clip(&mut self, rect: Rect) {
        if let Some(Target { target, .. }) = &self.target {
            unsafe { target.PushAxisAlignedClip(&rect_of(rect), D2D1_ANTIALIAS_MODE_ALIASED) };
        }
    }

    fn unclip(&mut self) {
        if let Some(Target { target, .. }) = &self.target {
            unsafe { target.PopAxisAlignedClip() };
        }
    }

    fn shrink(&mut self, rect: Rect, factor: f32) {
        let middle = Vector2 {
            X: rect.x + rect.w / 2.0,
            Y: rect.y + rect.h / 2.0,
        };
        if let Some(Target { target, .. }) = &self.target {
            let smaller = Matrix3x2::translation(-middle.X, -middle.Y)
                * Matrix3x2::scale(factor, factor)
                * Matrix3x2::translation(middle.X, middle.Y);
            unsafe { target.SetTransform(&smaller) };
        }
    }

    fn unshrink(&mut self) {
        if let Some(Target { target, .. }) = &self.target {
            unsafe { target.SetTransform(&Matrix3x2::identity()) };
        }
    }

    /// Windows' text field is over this, except under a sheet.
    fn field(&mut self, rect: Rect, words: &str, lines: Option<u32>, color: Color) {
        self.write(rect, words, Type::Help, lines, color);
    }
}

#[cfg(test)]
mod tests {
    use super::super::kept_texts::tests::{show, vocabulary};
    use super::super::node::Layout;
    use super::*;

    // Failure modes covered:
    // 1. A long page sets its texts again at each notch of the wheel, though they are kept.
    // 2. A kept text has another size than one that is set anew.

    /// Without a window. It sets every text and draws nothing.
    fn windowless() -> Direct2d {
        Direct2d::new(HWND::default(), (1040, 668), 1.0, 1.0).unwrap()
    }

    fn places(page: &Layout) -> Vec<Rect> {
        page.items.iter().map(|item| item.rect).collect()
    }

    #[test]
    fn a_long_page_scrolls_without_setting_its_texts_again() {
        let model = vocabulary(1000);
        let mut draw = windowless();
        let mut pass = || {
            draw.set = 0;
            for at in (0..=3).chain((0..=3).rev()) {
                let scrolled = at as f32 * 120.0;
                let page = show(&model, 1040.0, scrolled, &mut draw, Direct2d::end_layout);
                draw.texts.end_frame();
                if at == 3 {
                    let anew = show(
                        &model,
                        1040.0,
                        scrolled,
                        &mut windowless(),
                        Direct2d::end_layout,
                    );
                    assert_eq!(places(&page), places(&anew));
                }
            }
            draw.set
        };
        assert!(pass() > 3000, "the page is too short for this test");
        assert_eq!(pass(), 0);
    }
}
