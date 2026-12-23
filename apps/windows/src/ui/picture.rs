//! Draws a page into a picture where there is no Direct2D, with this system's own font. For
//! looking at pages without Windows. The window itself never uses it.

use super::canvas::{Canvas, Color, Measure, Picture, Rect, Type};
use super::icons::{Icon, STROKE, Step};
use std::collections::HashMap;
use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, PixmapRef, Stroke, Transform,
};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

pub struct PictureCanvas {
    pub pixels: Pixmap,
    scale: f32,
    text_scale: f32,
    fonts: HashMap<u16, Face<'static>>,
    clips: Vec<Rect>,
    transform: Transform,
}

impl PictureCanvas {
    /// `text_scale` is the text size Windows is set to, 1 at 100%.
    pub fn new(width: f32, height: f32, scale: f32, text_scale: f32) -> Self {
        let side = |v: f32| (v * scale).round() as u32;
        Self {
            pixels: Pixmap::new(side(width), side(height)).expect("a picture has a size"),
            scale,
            text_scale,
            fonts: HashMap::new(),
            clips: Vec::new(),
            transform: Transform::from_scale(scale, scale),
        }
    }

    fn face(&mut self, role: Type) -> &Face<'static> {
        self.fonts.entry(role.weight()).or_insert_with(|| {
            let mut face = crate::text::system_font().expect("this system has a font");
            face.set_variation(Tag::from_bytes(b"wght"), f32::from(role.weight()));
            face
        })
    }

    /// Splits `words` into lines, each with its width.
    fn lines(&mut self, words: &str, role: Type, width: f32, most: Option<u32>) -> Vec<Line> {
        let size = role.size() * self.text_scale;
        let tracking = role.tracking();
        let face = self.face(role);
        let em = size / f32::from(face.units_per_em());
        let advance = |c: char| {
            let glyph = face.glyph_index(c).unwrap_or(GlyphId(0));
            f32::from(face.glyph_hor_advance(glyph).unwrap_or_default()) * em + tracking
        };
        let mut lines: Vec<Line> = Vec::new();
        for paragraph in words.split('\n') {
            let mut line = Line::default();
            for word in paragraph.split_inclusive(' ') {
                let long: f32 = word.trim_end().chars().map(advance).sum();
                if line.width + long > width && !line.words.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                line.words.push_str(word);
                line.width += word.chars().map(advance).sum::<f32>();
            }
            lines.push(line);
        }
        let most = most.map_or(usize::MAX, |most| most as usize);
        let cut = lines.len() > most;
        lines.truncate(most);
        let last = lines.len() - 1;
        for (at, line) in lines.iter_mut().enumerate() {
            line.words.truncate(line.words.trim_end().len());
            line.width = line.words.chars().map(advance).sum();
            if line.width > width || (cut && at == last) {
                while line.width + advance('…') > width && line.words.pop().is_some() {
                    line.width = line.words.chars().map(advance).sum();
                }
                line.words.truncate(line.words.trim_end().len());
                line.words.push('…');
                line.width = line.words.chars().map(advance).sum();
            }
        }
        lines
    }

    fn mask(&self) -> Option<Mask> {
        let clip = self.clips.last()?;
        let mut mask = Mask::new(self.pixels.width(), self.pixels.height())?;
        let rect = tiny_skia::Rect::from_xywh(clip.x, clip.y, clip.w, clip.h)?;
        let path = PathBuilder::from_rect(rect);
        mask.fill_path(
            &path,
            FillRule::Winding,
            false,
            Transform::from_scale(self.scale, self.scale),
        );
        Some(mask)
    }

    fn fill_path(&mut self, path: &Path, color: Color, transform: Transform) {
        let mask = self.mask();
        self.pixels.fill_path(
            path,
            &paint(color),
            FillRule::Winding,
            self.transform.pre_concat(transform),
            mask.as_ref(),
        );
    }

    fn stroke_path(&mut self, path: &Path, width: f32, color: Color, transform: Transform) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let mask = self.mask();
        self.pixels.stroke_path(
            path,
            &paint(color),
            &stroke,
            self.transform.pre_concat(transform),
            mask.as_ref(),
        );
    }
}

#[derive(Default)]
struct Line {
    words: String,
    width: f32,
}

fn paint(color: Color) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(
        tiny_skia::Color::from_rgba(color.r, color.g, color.b, color.a).expect("a colour"),
    );
    paint
}

fn rounded(rect: Rect, radius: f32) -> Option<Path> {
    let r = radius.min(rect.w / 2.0).min(rect.h / 2.0);
    let k = r * 0.448;
    let (x, y, right, bottom) = (rect.x, rect.y, rect.right(), rect.bottom());
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(right - r, y);
    p.cubic_to(right - k, y, right, y + k, right, y + r);
    p.line_to(right, bottom - r);
    p.cubic_to(right, bottom - k, right - k, bottom, right - r, bottom);
    p.line_to(x + r, bottom);
    p.cubic_to(x + k, bottom, x, bottom - k, x, bottom - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish()
}

impl Measure for PictureCanvas {
    fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32) {
        let lines = self.lines(words, role, width, lines);
        let widest = lines.iter().map(|line| line.width).fold(0.0, f32::max);
        // Up to a whole pixel, so that the words are not wrapped again when they are drawn.
        (
            widest.ceil().min(width),
            lines.len() as f32 * role.line() * self.text_scale,
        )
    }
}

impl Canvas for PictureCanvas {
    fn scale(&self) -> f32 {
        self.scale
    }

    fn fill(&mut self, rect: Rect, radius: f32, color: Color) {
        if let Some(path) = rounded(rect, radius) {
            self.fill_path(&path, color, Transform::identity());
        }
    }

    fn edge(&mut self, rect: Rect, radius: f32, width: f32, color: Color) {
        if let Some(path) = rounded(rect.inset(width / 2.0), radius - width / 2.0) {
            self.stroke_path(&path, width, color, Transform::identity());
        }
    }

    fn write(&mut self, rect: Rect, words: &str, role: Type, lines: Option<u32>, color: Color) {
        let lines = self.lines(words, role, rect.w, lines);
        let height = role.line() * self.text_scale;
        let size = role.size() * self.text_scale;
        let tracking = role.tracking();
        let face = self.face(role);
        let em = size / f32::from(face.units_per_em());
        let (up, down) = (
            f32::from(face.ascender()) * em,
            f32::from(face.descender()) * em,
        );
        let mut outline = Outline::default();
        for (at, line) in lines.iter().enumerate() {
            let top = rect.y + at as f32 * height;
            outline.y = top + (height - (up - down)) / 2.0 + up;
            outline.x = rect.x;
            outline.em = em;
            for c in line.words.chars() {
                let glyph = face.glyph_index(c).unwrap_or(GlyphId(0));
                face.outline_glyph(glyph, &mut outline);
                outline.x +=
                    f32::from(face.glyph_hor_advance(glyph).unwrap_or_default()) * em + tracking;
            }
        }
        if let Some(path) = outline.path.finish() {
            self.fill_path(&path, color, Transform::identity());
        }
    }

    fn icon(&mut self, rect: Rect, icon: Icon, color: Color) {
        let shape = icon.shape();
        let mut p = PathBuilder::new();
        for step in shape.steps {
            match step {
                Step::Move(x, y) => p.move_to(x, y),
                Step::Line(x, y) => p.line_to(x, y),
                Step::Curve(ax, ay, bx, by, x, y) => p.cubic_to(ax, ay, bx, by, x, y),
                Step::Close => p.close(),
            }
        }
        let Some(path) = p.finish() else {
            return;
        };
        let factor = rect.w / shape.side;
        let place = Transform::from_translate(rect.x, rect.y).pre_scale(factor, factor);
        if shape.solid {
            self.fill_path(&path, color, place);
        } else {
            self.stroke_path(&path, STROKE, color, place);
        }
    }

    fn picture(&mut self, rect: Rect, picture: &Picture, alpha: f32) {
        let Some(pixels) = PixmapRef::from_bytes(&picture.rgba, picture.width, picture.height)
        else {
            return;
        };
        let paint = PixmapPaint {
            opacity: alpha,
            quality: FilterQuality::Bilinear,
            ..PixmapPaint::default()
        };
        let place = self.transform.pre_translate(rect.x, rect.y).pre_scale(
            rect.w / picture.width as f32,
            rect.h / picture.height as f32,
        );
        let mask = self.mask();
        self.pixels
            .draw_pixmap(0, 0, pixels, &paint, place, mask.as_ref());
    }

    fn clip(&mut self, rect: Rect) {
        self.clips.push(rect);
    }

    fn unclip(&mut self) {
        self.clips.pop();
    }

    fn shrink(&mut self, rect: Rect, factor: f32) {
        let (x, y) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        self.transform = self
            .transform
            .pre_translate(x, y)
            .pre_scale(factor, factor)
            .pre_translate(-x, -y);
    }

    fn unshrink(&mut self) {
        self.transform = Transform::from_scale(self.scale, self.scale);
    }

    fn field(&mut self, rect: Rect, words: &str, lines: Option<u32>, color: Color) {
        self.write(rect, words, Type::Help, lines, color);
    }
}

#[derive(Default)]
struct Outline {
    path: PathBuilder,
    x: f32,
    y: f32,
    em: f32,
}

impl Outline {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.em, self.y - y * self.em)
    }
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.move_to(x, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let (x, y) = self.at(x, y);
        self.path.line_to(x, y);
    }

    fn quad_to(&mut self, ax: f32, ay: f32, x: f32, y: f32) {
        let ((ax, ay), (x, y)) = (self.at(ax, ay), self.at(x, y));
        self.path.quad_to(ax, ay, x, y);
    }

    fn curve_to(&mut self, ax: f32, ay: f32, bx: f32, by: f32, x: f32, y: f32) {
        let ((ax, ay), (bx, by), (x, y)) = (self.at(ax, ay), self.at(bx, by), self.at(x, y));
        self.path.cubic_to(ax, ay, bx, by, x, y);
    }

    fn close(&mut self) {
        self.path.close();
    }
}
