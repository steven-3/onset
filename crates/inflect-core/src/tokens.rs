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
        let pair = ColorPair::new(0x102030, 0xBEB1DB);
        assert_eq!(pair.hex(false), 0x102030);
        assert_eq!(pair.hex(true), 0xBEB1DB);
        assert_eq!(pair.rgb(true), (0xBE, 0xB1, 0xDB));
    }

    /// WCAG 2 contrast of two opaque colours.
    fn contrast(a: ColorPair, b: ColorPair, dark: bool) -> f64 {
        let light = |pair: ColorPair| {
            let (r, g, b) = pair.rgb(dark);
            let part = |byte: u8| {
                let c = f64::from(byte) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_reads_on_every_surface_it_is_put_on() {
        use colors::*;
        let mut low = Vec::new();
        for dark in [false, true] {
            for (name, ink) in [
                ("text", TEXT),
                ("secondary", SECONDARY),
                ("muted", MUTED),
                ("link", LINK),
                ("danger", DANGER),
                ("warning", WARNING),
                ("success", SUCCESS),
            ] {
                for (on, surface) in [
                    ("rail", RAIL),
                    ("canvas", CANVAS),
                    ("panel", PANEL),
                    ("inset", INSET),
                ] {
                    let ratio = contrast(ink, surface, dark);
                    if ratio < 4.5 {
                        low.push(format!("{name} on {on}, dark {dark}: {ratio:.2}"));
                    }
                }
            }
            for (name, ink, surface, least) in [
                ("action", ON_ACTION, ACTION, 4.5),
                ("action hover", ON_ACTION, ACTION_HOVER, 4.5),
                ("action pressed", ON_ACTION, ACTION_PRESSED, 4.5),
                ("chosen row", TEXT, SELECTION, 4.5),
                ("chosen segment", TEXT, SEGMENT, 4.5),
                ("other segment", SECONDARY, TRACK, 4.5),
                ("bar text", BAR_TEXT, BAR_SURFACE, 4.5),
                ("bar quiet text", BAR_MUTED, BAR_SURFACE, 4.5),
                ("bar button", BAR_TEXT, BAR_CONTROL, 4.5),
                ("recording dot", BAR_RECORDING, BAR_SURFACE, 3.0),
                ("bar check", BAR_SUCCESS, BAR_SURFACE, 3.0),
                ("bar trouble", BAR_WARNING, BAR_SURFACE, 3.0),
                ("buddy event", BUDDY_EVENT, BAR_SURFACE, 4.5),
                ("buddy flight", BUDDY_FLIGHT, BAR_SURFACE, 4.5),
                ("buddy evening", BUDDY_EVENING, BAR_SURFACE, 4.5),
                ("buddy due", BUDDY_DUE, BAR_SURFACE, 4.5),
                ("buddy added", BUDDY_ADDED, BAR_SURFACE, 4.5),
                ("buddy waiting", BUDDY_WAITING, BAR_SURFACE, 4.5),
                ("buddy failure", BUDDY_FAILURE, BAR_SURFACE, 4.5),
                ("buddy shot", BUDDY_SHOT, BAR_SURFACE, 4.5),
                ("buddy schedule", BUDDY_SCHEDULE, BAR_SURFACE, 4.5),
                ("buddy answer", BUDDY_ANSWER, BAR_SURFACE, 4.5),
                ("buddy hint", BUDDY_HINT, BAR_SURFACE, 4.5),
                ("switch on", ACCENT, PANEL, 3.0),
                ("focus ring", FOCUS, CANVAS, 3.0),
            ] {
                let ratio = contrast(ink, surface, dark);
                if ratio < least {
                    low.push(format!("{name}, dark {dark}: {ratio:.2}"));
                }
            }
        }
        assert!(low.is_empty(), "{low:#?}");
    }
}
