use inflect_core::tokens::{type_size, type_weight};
use std::{fs, io, sync::OnceLock};
use tiny_skia::{Path, PathBuilder, Transform};
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

/// The system font in the two weights the bar uses.
pub(crate) struct Fonts {
    pub regular: Face<'static>,
    pub medium: Face<'static>,
}

impl Fonts {
    pub fn system() -> io::Result<Self> {
        Ok(Self {
            regular: system_font(type_weight::REGULAR, type_size::LABEL)?,
            medium: system_font(type_weight::MEDIUM, type_size::LABEL)?,
        })
    }
}

/// A font with one weight stays at that weight, and one drawn for one size stays as it is.
pub(crate) fn system_font(weight: u16, size: f32) -> io::Result<Face<'static>> {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    if FONT.get().is_none() {
        #[cfg(windows)]
        let bytes = {
            let fonts = std::path::PathBuf::from(
                std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into()),
            )
            .join("Fonts");
            // Windows 11 has Segoe UI Variable, and Windows 10 only Segoe UI. The others keep the
            // bar drawing where both are missing, which includes Wine.
            [
                "SegUIVar.ttf",
                "segoeui.ttf",
                "tahoma.ttf",
                "arial.ttf",
                "micross.ttf",
            ]
            .iter()
            .find_map(|name| {
                fs::read(fonts.join(name))
                    .ok()
                    .filter(|bytes| Face::parse(bytes, 0).is_ok())
            })
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "No usable font in the Windows Fonts folder",
                )
            })?
        };
        #[cfg(target_os = "macos")]
        let bytes = fs::read("/System/Library/Fonts/SFNS.ttf")?;
        #[cfg(not(any(windows, target_os = "macos")))]
        let bytes = fs::read("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")?;
        let _ = FONT.set(bytes);
    }
    let mut face = Face::parse(FONT.get().unwrap(), 0)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Cannot read system font"))?;
    let _ = face.set_variation(Tag::from_bytes(b"wght"), f32::from(weight));
    let _ = face.set_variation(Tag::from_bytes(b"opsz"), size);
    Ok(face)
}

/// An outlined single line, measured in logical pixels from its left edge and baseline.
pub(crate) struct Line {
    pub width: f32,
    pub cap_height: f32,
    path: Option<Path>,
}

impl Line {
    pub fn new(face: &Face<'_>, text: &str, size: f32, max_width: f32) -> Self {
        let em = size / face.units_per_em() as f32;
        let glyph = |c| {
            let id = face.glyph_index(c).unwrap_or(GlyphId(0));
            (
                id,
                f32::from(face.glyph_hor_advance(id).unwrap_or_default()) * em,
            )
        };
        // Reserve a stable cell for each digit so the timer doesn't jump as it ticks.
        let digit_width = glyph('0').1;
        let mut glyphs: Vec<(GlyphId, f32)> = Vec::new();
        let mut width = 0.0;
        for c in text.chars().filter(|c| !c.is_control()).take(256) {
            let (id, advance) = glyph(c);
            let cell = if c.is_ascii_digit() {
                digit_width
            } else {
                advance
            };
            if width + cell > max_width {
                let (dots, dots_width) = glyph('…');
                while width + dots_width > max_width && !glyphs.is_empty() {
                    width = glyphs.pop().unwrap().1;
                }
                glyphs.push((dots, width));
                width += dots_width;
                break;
            }
            glyphs.push((id, width + (cell - advance) / 2.0));
            width += cell;
        }
        let mut outline = Outline::default();
        for (id, x) in glyphs {
            outline.offset = x / em;
            face.outline_glyph(id, &mut outline);
        }
        let path = outline
            .path
            .finish()
            .and_then(|p| p.transform(Transform::from_scale(em, -em)));
        let cap_height = f32::from(face.capital_height().unwrap_or_else(|| face.ascender())) * em;
        Self {
            width,
            cap_height,
            path,
        }
    }

    pub fn at(&self, x: f32, baseline: f32) -> Option<Path> {
        self.path
            .clone()?
            .transform(Transform::from_translate(x, baseline))
    }
}

#[derive(Default)]
struct Outline {
    path: PathBuilder,
    offset: f32,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(x + self.offset, y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(x + self.offset, y);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(x1 + self.offset, y1, x + self.offset, y);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.path.cubic_to(
            x1 + self.offset,
            y1,
            x2 + self.offset,
            y2,
            x + self.offset,
            y,
        );
    }

    fn close(&mut self) {
        self.path.close();
    }
}
