//! What a page is drawn on. Everything here counts in pixels at 100%, from the window's top left.

use super::icons::Icon;
use inflect_core::tokens::{type_size, type_weight};
use std::sync::Arc;

pub use inflect_core::tokens::ColorPair as Ink;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn has(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    /// Smaller by `by` on every side.
    pub fn inset(self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            (self.w - 2.0 * by).max(0.0),
            (self.h - 2.0 * by).max(0.0),
        )
    }

    pub fn within(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }

    pub fn is_empty(self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// Its edges on whole pixels of a screen with `scale` pixels to one of these.
    pub fn snapped(self, scale: f32) -> Self {
        let snap = |v: f32| (v * scale).round() / scale;
        let (x, y) = (snap(self.x), snap(self.y));
        Self::new(x, y, snap(self.right()) - x, snap(self.bottom()) - y)
    }
}

/// An ink in one theme, `alpha` of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub fn of(ink: Ink, dark: bool, alpha: f32) -> Self {
        let (r, g, b) = ink.rgb(dark);
        let part = |byte: u8| f32::from(byte) / 255.0;
        Self {
            r: part(r),
            g: part(g),
            b: part(b),
            a: alpha,
        }
    }

    /// The colour `t` of the way to `to`.
    pub fn toward(self, to: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            r: mix(self.r, to.r),
            g: mix(self.g, to.g),
            b: mix(self.b, to.b),
            a: mix(self.a, to.a),
        }
    }
}

/// The type roles of `design/DESIGN.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    PageTitle,
    SheetTitle,
    /// The name beside the logo.
    Brand,
    /// Words the person said.
    Words,
    Label,
    /// The chosen row of the sidebar.
    LabelChosen,
    /// Group names, buttons and values.
    Control,
    Help,
}

impl Type {
    pub const fn size(self) -> f32 {
        match self {
            Self::PageTitle => type_size::PAGE,
            Self::SheetTitle => type_size::SECTION,
            Self::Brand => type_size::INTRO,
            Self::Words => type_size::ENTRY,
            Self::Label | Self::LabelChosen => type_size::LABEL,
            Self::Control | Self::Help => type_size::CONTROL,
        }
    }

    pub const fn line(self) -> f32 {
        match self {
            Self::PageTitle => type_size::LINE_PAGE,
            Self::SheetTitle => type_size::LINE_SECTION,
            Self::Brand | Self::Words => type_size::LINE_ENTRY,
            Self::Label | Self::LabelChosen => type_size::LINE_LABEL,
            Self::Control | Self::Help => type_size::LINE_CONTROL,
        }
    }

    pub const fn weight(self) -> u16 {
        match self {
            Self::PageTitle | Self::SheetTitle | Self::Brand => type_weight::SEMIBOLD,
            Self::LabelChosen | Self::Control => type_weight::MEDIUM,
            Self::Words | Self::Label | Self::Help => type_weight::REGULAR,
        }
    }

    /// Between letters.
    pub fn tracking(self) -> f32 {
        match self {
            Self::PageTitle => type_size::TRACKING_PAGE * self.size(),
            _ => 0.0,
        }
    }
}

/// A picture in premultiplied RGBA. `key` tells two pictures apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub key: u64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// Says how much room words take. Kept apart from drawing so that layout can be tested without a
/// screen or a font.
pub trait Measure {
    /// The width and height of `words` set in `role`, wrapped at `width` and cut after `lines`.
    fn words(&mut self, words: &str, role: Type, width: f32, lines: Option<u32>) -> (f32, f32);
}

/// Direct2D on Windows, `picture.rs` elsewhere.
pub trait Canvas: Measure {
    /// How many pixels of the screen one pixel here is.
    fn scale(&self) -> f32;
    fn fill(&mut self, rect: Rect, radius: f32, color: Color);
    /// A line of `width` along the inside of `rect`.
    fn edge(&mut self, rect: Rect, radius: f32, width: f32, color: Color);
    fn write(&mut self, rect: Rect, words: &str, role: Type, lines: Option<u32>, color: Color);
    fn icon(&mut self, rect: Rect, icon: Icon, color: Color);
    fn picture(&mut self, rect: Rect, picture: &Picture, alpha: f32);
    /// Draws nothing outside `rect` until `unclip`.
    fn clip(&mut self, rect: Rect);
    fn unclip(&mut self);
    /// Draws at `factor` of the size around the middle of `rect` until `unshrink`.
    fn shrink(&mut self, rect: Rect, factor: f32);
    fn unshrink(&mut self);
    /// The words inside a text field. Windows' own text field draws them itself.
    fn field(&mut self, rect: Rect, words: &str, lines: Option<u32>, color: Color);
}
