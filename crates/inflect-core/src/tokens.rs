//! Shared visual design tokens generated from `design/tokens.toml`.
//! Platform shells read these constants so palette, radii, spacing, type scale,
//! bar geometry, and animation durations come from a single source.

#[path = "tokens_generated.rs"]
mod generated;

pub use generated::{
    bar, colors, duration_ms, layout, motion, radius, space, type_size, type_weight,
};

/// An sRGB colour pair with light and dark 24-bit `0xRRGGBB` values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorPair {
    pub light: u32,
    pub dark: u32,
}

impl ColorPair {
    pub const fn new(light: u32, dark: u32) -> Self {
        Self { light, dark }
    }

    pub const fn hex(self, dark: bool) -> u32 {
        if dark { self.dark } else { self.light }
    }

    pub const fn rgb(self, dark: bool) -> (u8, u8, u8) {
        let hex = self.hex(dark);
        ((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_pair_selects_theme_and_splits_rgb_bytes() {
        assert_eq!(colors::CANVAS.hex(false), 0xFAF9F6);
        assert_eq!(colors::CANVAS.hex(true), 0x292826);
        assert_eq!(colors::BAR_SHADOW.rgb(false), (27, 23, 18));
        assert_eq!(colors::ACCENT.rgb(true), (0xBE, 0xB1, 0xDB));
    }

    #[test]
    fn key_bar_and_timing_tokens_match_spec() {
        assert_eq!(bar::WIDTH, 544.0);
        assert_eq!(bar::HEIGHT, 64.0);
        assert_eq!(bar::WINDOWS_WIDTH, 320.0);
        assert_eq!(bar::WINDOWS_HEIGHT, 48.0);
        assert_eq!(duration_ms::PROCESSING_DELAY, 150);
        assert_eq!(duration_ms::CONFIRMATION, 900);
    }
}
