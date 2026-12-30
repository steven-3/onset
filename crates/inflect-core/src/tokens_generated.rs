// Generated from design/tokens.toml. Do not edit; edit design/tokens.toml and run `make tokens`.

use super::ColorPair;

pub mod colors {
    use super::ColorPair;

    pub const RAIL: ColorPair = ColorPair::new(0xECEDEF, 0x131416);
    pub const CANVAS: ColorPair = ColorPair::new(0xF8F8F9, 0x1C1D20);
    pub const PANEL: ColorPair = ColorPair::new(0xFFFFFF, 0x232529);
    pub const INSET: ColorPair = ColorPair::new(0xFFFFFF, 0x2D2F34);
    pub const HOVER: ColorPair = ColorPair::new(0xF1F2F4, 0x34373D);
    pub const PRESSED: ColorPair = ColorPair::new(0xE4E6E9, 0x3C4046);
    pub const SELECTION: ColorPair = ColorPair::new(0xDCDEE2, 0x2A2C30);
    pub const TRACK: ColorPair = ColorPair::new(0xE9EBEE, 0x17181A);
    pub const SEGMENT: ColorPair = ColorPair::new(0xFFFFFF, 0x373A40);
    pub const DESKTOP: ColorPair = ColorPair::new(0xD5D8DD, 0x303236);
    pub const TEXT: ColorPair = ColorPair::new(0x17181A, 0xF4F5F6);
    pub const SECONDARY: ColorPair = ColorPair::new(0x4A4E55, 0xB4B7BD);
    pub const MUTED: ColorPair = ColorPair::new(0x62666E, 0x9DA1A9);
    pub const EDGE: ColorPair = ColorPair::new(0xE0E1E4, 0x37393D);
    pub const DIVIDER: ColorPair = ColorPair::new(0xECEDEF, 0x323438);
    pub const CONTROL_EDGE: ColorPair = ColorPair::new(0x7D818A, 0x80848C);
    pub const FOCUS: ColorPair = ColorPair::new(0x1F66D6, 0x7DB0FF);
    pub const ACTION: ColorPair = ColorPair::new(0x17181A, 0xF4F5F6);
    pub const ON_ACTION: ColorPair = ColorPair::new(0xFFFFFF, 0x17181A);
    pub const ACTION_HOVER: ColorPair = ColorPair::new(0x2E3035, 0xFFFFFF);
    pub const ACTION_PRESSED: ColorPair = ColorPair::new(0x44474E, 0xD5D8DC);
    pub const ACCENT: ColorPair = ColorPair::new(0x2F7BEE, 0x4A8DF6);
    pub const ON_ACCENT: ColorPair = ColorPair::new(0xFFFFFF, 0xFFFFFF);
    pub const LINK: ColorPair = ColorPair::new(0x1F66D6, 0x7DB0FF);
    pub const TOGGLE_OFF: ColorPair = ColorPair::new(0xC6C9CF, 0x43464D);
    pub const BLOOD: ColorPair = ColorPair::new(0xB4121F, 0xE22A42);
    pub const BLOOD_BRIGHT: ColorPair = ColorPair::new(0xE5303B, 0xFF5A5F);
    pub const BLOOD_DEEP: ColorPair = ColorPair::new(0x6E0A14, 0x5A0A12);
    pub const SHOW_EMBER: ColorPair = ColorPair::new(0xE8833A, 0xE8833A);
    pub const SHOW_EMBER_LOW: ColorPair = ColorPair::new(0xB3541E, 0xB3541E);
    pub const SHOW_EMBER_DEEP: ColorPair = ColorPair::new(0x6B2E10, 0x6B2E10);
    pub const SHOW_ROSE_LOW: ColorPair = ColorPair::new(0xA9564E, 0xA9564E);
    pub const SHOW_ROSE_DEEP: ColorPair = ColorPair::new(0x6B3A36, 0x6B3A36);
    pub const SHOW_THIRD: ColorPair = ColorPair::new(0x8F2E3B, 0x8F2E3B);
    pub const SHOW_FOURTH: ColorPair = ColorPair::new(0x6A6D74, 0x6A6D74);
    pub const RECORDING: ColorPair = ColorPair::new(0xE5372E, 0xFF5A52);
    pub const SUCCESS: ColorPair = ColorPair::new(0x19713F, 0x6CC892);
    pub const WARNING: ColorPair = ColorPair::new(0x8A5A00, 0xF0B95A);
    pub const DANGER: ColorPair = ColorPair::new(0xB3261E, 0xFF938A);
    pub const BAR_SURFACE: ColorPair = ColorPair::new(0x1B1C1F, 0x1B1C1F);
    pub const BAR_EDGE: ColorPair = ColorPair::new(0x3A3B3E, 0x3A3B3E);
    pub const BAR_TEXT: ColorPair = ColorPair::new(0xF4F5F6, 0xF4F5F6);
    pub const BAR_MUTED: ColorPair = ColorPair::new(0xA5A8AE, 0xA5A8AE);
    pub const BAR_CONTROL: ColorPair = ColorPair::new(0x323438, 0x323438);
    pub const BAR_CONTROL_HOVER: ColorPair = ColorPair::new(0x43464D, 0x43464D);
    pub const BAR_RECORDING: ColorPair = ColorPair::new(0xFF5A52, 0xFF5A52);
    pub const BAR_SUCCESS: ColorPair = ColorPair::new(0x6CC892, 0x6CC892);
    pub const BAR_NOTCH: ColorPair = ColorPair::new(0x000000, 0x000000);
    pub const BAR_SHADOW: ColorPair = ColorPair::new(0x000000, 0x000000);
    pub const BAR_WARNING: ColorPair = ColorPair::new(0xF0B95A, 0xF0B95A);
    pub const BUDDY_EVENT: ColorPair = ColorPair::new(0xFF9F91, 0xFF9F91);
    pub const BUDDY_FLIGHT: ColorPair = ColorPair::new(0x83C7FA, 0x83C7FA);
    pub const BUDDY_EVENING: ColorPair = ColorPair::new(0xBBC9F7, 0xBBC9F7);
    pub const BUDDY_DUE: ColorPair = ColorPair::new(0xFFCB72, 0xFFCB72);
    pub const BUDDY_ADDED: ColorPair = ColorPair::new(0x7ADABA, 0x7ADABA);
    pub const BUDDY_WAITING: ColorPair = ColorPair::new(0xFFB084, 0xFFB084);
    pub const BUDDY_FAILURE: ColorPair = ColorPair::new(0xFF909E, 0xFF909E);
    pub const BUDDY_WAITING_WORD: ColorPair = ColorPair::new(0xFFA04D, 0xFFA04D);
    pub const BUDDY_FAILURE_WORD: ColorPair = ColorPair::new(0xFF6B60, 0xFF6B60);
    pub const BUDDY_SHOT: ColorPair = ColorPair::new(0x8CDADA, 0x8CDADA);
    pub const BUDDY_SCHEDULE: ColorPair = ColorPair::new(0xFFB7A5, 0xFFB7A5);
    pub const BUDDY_ANSWER: ColorPair = ColorPair::new(0x90B6FF, 0x90B6FF);
    pub const BUDDY_HINT: ColorPair = ColorPair::new(0xE9D788, 0xE9D788);
    pub const CLOSE: ColorPair = ColorPair::new(0xFF5F57, 0xFF5F57);
    pub const MINIMIZE: ColorPair = ColorPair::new(0xFEBC2E, 0xFEBC2E);
    pub const ZOOM: ColorPair = ColorPair::new(0x28C840, 0x28C840);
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
    pub const CARD: f32 = 14.0;
}

pub mod radius {
    pub const CARD: f32 = 12.0;
    pub const BADGE: f32 = 5.0;
    pub const CONTROL: f32 = 8.0;
    pub const ROW: f32 = 8.0;
    pub const SAMPLE: f32 = 12.0;
    pub const MENU: f32 = 12.0;
    pub const WINDOW: f32 = 14.0;
    pub const STRIP: f32 = 24.0;
    pub const BAR_SURFACE: f32 = 24.0;
    pub const BAR_SURFACE_INNER: f32 = 23.0;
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
    pub const LINE_CONTROL: f32 = 18.0;
    pub const LINE_LABEL: f32 = 20.0;
    pub const LINE_ENTRY: f32 = 22.0;
    pub const LINE_PAGE: f32 = 32.0;
    pub const TRACKING_PAGE: f32 = -0.015;
    pub const LINE_SECTION: f32 = 26.0;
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
    pub const NOT_PASTED: u64 = 8000;
    pub const HELPER_WAITING: u64 = 12000;
    pub const HELPER_NEWS: u64 = 5000;
    pub const HELPER_ANSWER: u64 = 6000;
    pub const HELPER_ANSWER_WORD: u64 = 280;
    pub const HELPER_SHOW: u64 = 6000;
    pub const BUDDY_TURN: u64 = 300;
    pub const BUDDY_GLANCE: u64 = 480;
    pub const BUDDY_REST_MIN: u64 = 60000;
    pub const BUDDY_REST_MAX: u64 = 120000;
    pub const BUDDY_IDLE_LIMIT: u64 = 120000;
    pub const BUDDY_PULSE: u64 = 1500;
    pub const BUDDY_FRAME: u64 = 33;
}

pub mod motion {
    pub const PRESSED_SCALE: f64 = 0.97;
    pub const DISABLED_OPACITY: f64 = 0.46;
    pub const CURVE_C1_X: f64 = 0.22;
    pub const CURVE_C1_Y: f64 = 0.7;
    pub const CURVE_C2_X: f64 = 0.26;
    pub const CURVE_C2_Y: f64 = 1.0;
    pub const POINTER_C1_X: f64 = 0.23;
    pub const POINTER_C1_Y: f64 = 1.0;
    pub const POINTER_C2_X: f64 = 0.32;
    pub const POINTER_C2_Y: f64 = 1.0;
    pub const SCRIM_OPACITY: f64 = 0.32;
    pub const PRESSED_OPACITY: f64 = 0.82;
}

pub mod bar {
    pub const WAVEFORM_MIN: f32 = 4.0;
    pub const WAVEFORM_MAX: f32 = 30.0;
    pub const WAVEFORM_WORDS_COUNT: f32 = 5.0;
    pub const WIDTH: f32 = 544.0;
    pub const HEIGHT: f32 = 64.0;
    pub const COMPACT_WIDTH: f32 = 352.0;
    pub const COMPACT_HEIGHT: f32 = 48.0;
    pub const WINDOWS_WIDTH: f32 = 480.0;
    pub const WINDOWS_HEIGHT: f32 = 48.0;
    pub const WINDOWS_PAD: f32 = 24.0;
    pub const CONTROL: f32 = 32.0;
    pub const STOP_GLYPH: f32 = 12.0;
    pub const STOP_GLYPH_RADIUS: f32 = 2.0;
    pub const RECOVERY_WIDTH: f32 = 126.0;
    pub const WAVEFORM_STEP: f32 = 6.0;
    pub const WAVEFORM_STROKE_MAC: f32 = 3.0;
    pub const WAVEFORM_STROKE_WINDOWS: f32 = 3.0;
    pub const WAVEFORM_COUNT: f32 = 28.0;
    pub const INSET: f32 = 18.0;
    pub const GAP: f32 = 14.0;
    pub const DOT: f32 = 8.0;
    pub const SYMBOL: f32 = 16.0;
    pub const SYMBOL_STROKE: f32 = 1.75;
    pub const NOTCH_EAR: f32 = 58.0;
    pub const NOTCH_FLARE: f32 = 8.0;
    pub const NOTCH_RADIUS: f32 = 12.0;
    pub const NOTCH_RADIUS_OPEN: f32 = 22.0;
    pub const NOTCH_INSET: f32 = 19.0;
    pub const NOTCH_LINE: f32 = 34.0;
    pub const NOTCH_LINES: f32 = 56.0;
    pub const NOTCH_BUTTON: f32 = 26.0;
    pub const NOTCH_STOP: f32 = 22.0;
    pub const NOTCH_STOP_GLYPH: f32 = 8.0;
    pub const NOTCH_WAVE: f32 = 20.0;
    pub const NOTCH_WIDE: f32 = 420.0;
    pub const BUDDY_WIDTH: f32 = 30.0;
    pub const BUDDY_MENU_WIDTH: f32 = 18.0;
    pub const BUDDY_COMPACT: f32 = 18.0;
    pub const BUDDY_HEADER: f32 = 44.0;
    pub const BUDDY_COMPACT_HEADER: f32 = 34.0;
    pub const BUDDY_WING: f32 = 136.0;
    pub const BUDDY_INSET: f32 = 16.0;
    pub const BUDDY_RADIUS: f32 = 22.0;
    pub const BUDDY_SYMBOL: f32 = 56.0;
    pub const BUDDY_SOURCE: f32 = 18.0;
    pub const BUDDY_ROW_SOURCE: f32 = 14.0;
    pub const BUDDY_FIELD: f32 = 40.0;
    pub const BUDDY_GLYPH: f32 = 15.0;
    pub const BUDDY_DOT: f32 = 3.0;
    pub const BUDDY_GLOW: f32 = 36.0;
    pub const BUDDY_GRID: f32 = 48.0;
    pub const ALERT_WIDTH: f32 = 528.0;
    pub const ALERT_WIDE: f32 = 600.0;
    pub const ALERT_ROW: f32 = 18.0;
    pub const ALERT_BUTTON: f32 = 28.0;
    pub const ALERT_WHEN_GAP: f32 = 12.0;
    pub const ALERT_PAD: f32 = 14.0;
    pub const SHOW_LINE: f32 = 20.0;
    pub const SHOW_DAY: f32 = 72.0;
    pub const SHOW_TODAY: f32 = 20.0;
    pub const SHOW_HILL: f32 = 56.0;
    pub const SHOW_SKY: f32 = 34.0;
    pub const SHOW_DEGREES: f32 = 36.0;
    pub const SHOW_BAR: f32 = 6.0;
    pub const SHOW_PICTURE: f32 = 236.0;
    pub const SHOW_PICTURES: f32 = 120.0;
    pub const SHOW_PICTURE_MIN: f32 = 96.0;
    pub const SHOW_MAP: f32 = 184.0;
    pub const SHOW_DROP: f32 = 30.0;
    pub const SHOW_ROW: f32 = 28.0;
    pub const SHOW_RULE: f32 = 2.0;
    pub const SHOW_EVENT: f32 = 6.0;
    pub const SHOW_RING: f32 = 72.0;
    pub const SHOW_PIE: f32 = 96.0;
    pub const SHOW_STROKE: f32 = 8.0;
    pub const SHOW_CHART: f32 = 96.0;
    pub const SHOW_COLUMN: f32 = 24.0;
    pub const SHOW_CELL: f32 = 14.0;
    pub const SHOW_HABIT: f32 = 20.0;
    pub const SHOW_DATE: f32 = 26.0;
    pub const SHOW_HOUR: f32 = 24.0;
    pub const SHOW_HOURS: f32 = 288.0;
    pub const SHOW_TAG: f32 = 22.0;
    pub const SHOW_LEAST: f32 = 132.0;
    pub const SHOW_MOST: f32 = 620.0;
    pub const SHADOW_DROP: f32 = 6.0;
    pub const SHADOW_BLUR: f32 = 18.0;
    pub const SHADOW_ALPHA: f32 = 0.32;
}

pub mod layout {
    pub const PAGE_MARGIN: f32 = 36.0;
    pub const NAV_ROW: f32 = 34.0;
    pub const APP_ICON: f32 = 32.0;
    pub const APP_ICON_SMALL: f32 = 24.0;
    pub const SETTING_ROW: f32 = 50.0;
    pub const SETTING_ROW_HELP: f32 = 62.0;
    pub const STATUS_ITEM: f32 = 32.0;
    pub const WINDOW_WIDTH: f32 = 1040.0;
    pub const WINDOW_HEIGHT: f32 = 700.0;
    pub const SETUP_WIDTH: f32 = 680.0;
    pub const SETUP_HEIGHT: f32 = 564.0;
    pub const RAIL: f32 = 212.0;
    pub const PAGE_WIDTH: f32 = 752.0;
    pub const POPOVER: f32 = 376.0;
    pub const CORRECTION: f32 = 414.0;
    pub const CONTROL: f32 = 30.0;
    pub const FIELD: f32 = 34.0;
    pub const TARGET: f32 = 28.0;
    pub const KEY_HEIGHT: f32 = 24.0;
    pub const BADGE: f32 = 22.0;
    pub const DOT: f32 = 7.0;
    pub const WAITING_DOT: f32 = 5.0;
    pub const SEARCH: f32 = 230.0;
    pub const HEADER: f32 = 78.0;
    pub const EMPTY: f32 = 350.0;
    pub const TOGGLE_WIDTH: f32 = 38.0;
    pub const TOGGLE_HEIGHT: f32 = 22.0;
    pub const THUMB: f32 = 18.0;
    pub const PROGRESS: f32 = 5.0;
    pub const ICON: f32 = 16.0;
    pub const WINDOW_MIN_WIDTH: f32 = 760.0;
    pub const WINDOW_MIN_HEIGHT: f32 = 480.0;
    pub const COMPACT_RAIL_MAC: f32 = 96.0;
    pub const SHEET: f32 = 480.0;
    pub const SHEET_LIST: f32 = 400.0;
    pub const TEXT_AREA: f32 = 112.0;
}
