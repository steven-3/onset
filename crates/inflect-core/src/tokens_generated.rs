// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

use super::ColorPair;

pub mod colors {
    use super::ColorPair;

    pub const PROOF_PLATE: ColorPair = ColorPair::new(0xD9DBDF, 0xD9DBDF);
    pub const ICON_PLATE: ColorPair = ColorPair::new(0xE6E6E8, 0xE6E6E8);
    pub const SIGNATURE_PLATE: ColorPair = ColorPair::new(0x242426, 0x242426);
    pub const CANVAS: ColorPair = ColorPair::new(0xFAF9F6, 0x292826);
    pub const RAIL: ColorPair = ColorPair::new(0xF1F0EC, 0x232220);
    pub const PANEL: ColorPair = ColorPair::new(0xF2F1ED, 0x32312F);
    pub const INSET: ColorPair = ColorPair::new(0xEFEDE9, 0x363532);
    pub const HOVER: ColorPair = ColorPair::new(0xEAE8E3, 0x3A3936);
    pub const PRESSED: ColorPair = ColorPair::new(0xDFDDD7, 0x474543);
    pub const DESKTOP: ColorPair = ColorPair::new(0xE4E2DD, 0x393735);
    pub const SELECTION: ColorPair = ColorPair::new(0xE5E3DD, 0x41403D);
    pub const TEXT: ColorPair = ColorPair::new(0x262521, 0xF5F3EF);
    pub const SECONDARY: ColorPair = ColorPair::new(0x44423E, 0xDFDCD6);
    pub const MUTED: ColorPair = ColorPair::new(0x5F5B55, 0xBFBAB2);
    pub const CONTROL_EDGE: ColorPair = ColorPair::new(0x76736C, 0xA6A099);
    pub const DIVIDER: ColorPair = ColorPair::new(0xE6E4DE, 0x403F3C);
    pub const FOCUS: ColorPair = ColorPair::new(0x34322D, 0xEEECE6);
    pub const ACCENT: ColorPair = ColorPair::new(0x625387, 0xBEB1DB);
    pub const ON_ACCENT: ColorPair = ColorPair::new(0xFCFAFF, 0x272237);
    pub const DANGER: ColorPair = ColorPair::new(0x913D40, 0xF0B0A9);
    pub const ACTION_HOVER: ColorPair = ColorPair::new(0x574878, 0xCDC1E7);
    pub const ACTION_PRESSED: ColorPair = ColorPair::new(0x483A68, 0xAD9DCD);
    pub const CLOSE: ColorPair = ColorPair::new(0xFF5F57, 0xFF5F57);
    pub const MINIMIZE: ColorPair = ColorPair::new(0xFEBC2E, 0xFEBC2E);
    pub const ZOOM: ColorPair = ColorPair::new(0x28C840, 0x28C840);
    pub const BAR_EDGE: ColorPair = ColorPair::new(0xD6D4CE, 0x494744);
    pub const BAR_STOP: ColorPair = ColorPair::new(0xD6CBED, 0xBEB1DB);
    pub const BAR_ON_STOP: ColorPair = ColorPair::new(0x413454, 0x272237);
    pub const BAR_SHADOW: ColorPair = ColorPair::new(0x1B1712, 0x1B1712);
}

pub mod space {
    pub const HAIRLINE: f32 = 1.0;
    pub const OPTICAL: f32 = 2.0;
    pub const BAR: f32 = 3.0;
    pub const UNIT: f32 = 4.0;
    pub const TIGHT: f32 = 6.0;
    pub const SMALL: f32 = 8.0;
    pub const INSET: f32 = 10.0;
    pub const GAP: f32 = 12.0;
    pub const ROW: f32 = 16.0;
    pub const MENU: f32 = 20.0;
    pub const SECTION: f32 = 24.0;
    pub const LARGE: f32 = 28.0;
    pub const PAGE: f32 = 32.0;
    pub const GROUP: f32 = 36.0;
    pub const SETUP: f32 = 40.0;
    pub const BLOCK: f32 = 48.0;
}

pub mod radius {
    pub const SIGNAL: f32 = 2.0;
    pub const BADGE: f32 = 5.0;
    pub const CONTROL: f32 = 7.0;
    pub const ROW: f32 = 8.0;
    pub const SAMPLE: f32 = 12.0;
    pub const MENU: f32 = 14.0;
    pub const WINDOW: f32 = 14.0;
    pub const STRIP: f32 = 24.0;
    pub const BAR_SURFACE: f32 = 11.0;
    pub const BAR_SURFACE_INNER: f32 = 10.0;
    pub const BAR_KEYCAP_INNER: f32 = 4.0;
}

pub mod type_size {
    pub const SMALL: f32 = 12.0;
    pub const CONTROL: f32 = 13.0;
    pub const LABEL: f32 = 14.0;
    pub const ENTRY: f32 = 15.0;
    pub const INTRO: f32 = 16.0;
    pub const SELECTED: f32 = 17.0;
    pub const PROMPT: f32 = 18.0;
    pub const SECTION: f32 = 20.0;
    pub const BLOCKER: f32 = 22.0;
    pub const BRAND: f32 = 24.0;
    pub const PAGE: f32 = 26.0;
}

pub mod type_weight {
    pub const REGULAR: u16 = 400;
    pub const MEDIUM: u16 = 500;
    pub const SEMIBOLD: u16 = 600;
    pub const BOLD: u16 = 700;
}

pub mod duration_ms {
    pub const CHANGE: u64 = 180;
    pub const POINTER: u64 = 120;
    pub const PROGRESS: u64 = 140;
    pub const POPOVER_ENTER: u64 = 180;
    pub const POPOVER_LEAVE: u64 = 140;
    pub const BAR_MORPH: u64 = 190;
    pub const BAR_FEEDBACK: u64 = 120;
    pub const BAR_LEAVE: u64 = 150;
    pub const PROCESSING_DELAY: u64 = 150;
    pub const CONFIRMATION: u64 = 900;
    pub const HINT: u64 = 3000;
    pub const NOTICE: u64 = 4000;
}

pub mod motion {
    pub const PRESSED_SCALE: f64 = 0.97;
    pub const CURVE_C1_X: f64 = 0.22;
    pub const CURVE_C1_Y: f64 = 0.7;
    pub const CURVE_C2_X: f64 = 0.26;
    pub const CURVE_C2_Y: f64 = 1.0;
    pub const POINTER_C1_X: f64 = 0.23;
    pub const POINTER_C1_Y: f64 = 1.0;
    pub const POINTER_C2_X: f64 = 0.32;
    pub const POINTER_C2_Y: f64 = 1.0;
}

pub mod bar {
    pub const WIDTH: f32 = 544.0;
    pub const HEIGHT: f32 = 64.0;
    pub const COMPACT_WIDTH: f32 = 352.0;
    pub const COMPACT_HEIGHT: f32 = 48.0;
    pub const WINDOWS_WIDTH: f32 = 320.0;
    pub const WINDOWS_HEIGHT: f32 = 48.0;
    pub const WINDOWS_PAD: f32 = 16.0;
    pub const CONTROL: f32 = 32.0;
    pub const STOP_GLYPH: f32 = 12.0;
    pub const STOP_GLYPH_RADIUS: f32 = 2.0;
    pub const LABEL_INSET: f32 = 48.0;
    pub const RECOVERY_WIDTH: f32 = 126.0;
    pub const WAVEFORM_STEP: f32 = 5.0;
    pub const WAVEFORM_STROKE_MAC: f32 = 3.0;
    pub const WAVEFORM_STROKE_WINDOWS: f32 = 2.6;
}

pub mod layout {
    pub const STATUS_ITEM: f32 = 32.0;
    pub const WINDOW_WIDTH: f32 = 960.0;
    pub const WINDOW_HEIGHT: f32 = 664.0;
    pub const SETUP_WIDTH: f32 = 680.0;
    pub const SETUP_HEIGHT: f32 = 564.0;
    pub const RAIL: f32 = 196.0;
    pub const COMPACT_RAIL: f32 = 60.0;
    pub const PAGE_WIDTH: f32 = 700.0;
    pub const POPOVER: f32 = 376.0;
    pub const CORRECTION: f32 = 414.0;
    pub const CONTROL: f32 = 30.0;
    pub const FIELD: f32 = 36.0;
    pub const TARGET: f32 = 28.0;
    pub const PRIMARY: f32 = 34.0;
    pub const KEY: f32 = 72.0;
    pub const KEY_HEIGHT: f32 = 24.0;
    pub const BADGE: f32 = 22.0;
    pub const DOT: f32 = 6.0;
    pub const SEARCH: f32 = 228.0;
    pub const HEADER: f32 = 80.0;
    pub const EMPTY: f32 = 350.0;
    pub const TOGGLE_WIDTH: f32 = 32.0;
    pub const TOGGLE_HEIGHT: f32 = 18.0;
    pub const THUMB: f32 = 12.0;
    pub const PROGRESS: f32 = 5.0;
}
