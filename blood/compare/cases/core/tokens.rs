use crate::table::Module;
use inflect_core::tokens::{
    ColorPair, bar, colors, duration_ms, layout, motion, radius, space, type_size, type_weight,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct Pair {
    light: u32,
    dark: u32,
}

#[derive(Serialize)]
struct Some {
    rail: Pair,
    unit: f32,
    card: f32,
    tracking: f32,
    bold: u16,
    hint: u64,
    scale: f64,
    stroke: f32,
    rows: f32,
}

/// The values of both sides are written by one script, so one of each kind is enough here.
pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut color = || (random.next() >> 40) as u32;
    let pairs: Vec<Pair> = (0..2_000).map(|_| Pair { light: color(), dark: color() }).collect();
    module.case("rgb", pairs, |pair| {
        let of = |dark| {
            let (r, g, b) = ColorPair::new(pair.light, pair.dark).rgb(dark);
            [r, g, b]
        };
        json!({"light": of(false), "dark": of(true)})
    });
    module.case("some", [true], |_| {
        Some {
            rail: Pair { light: colors::RAIL.light, dark: colors::RAIL.dark },
            unit: space::UNIT,
            card: radius::CARD,
            tracking: type_size::TRACKING_PAGE,
            bold: type_weight::BOLD,
            hint: duration_ms::HINT,
            scale: motion::PRESSED_SCALE,
            stroke: bar::SYMBOL_STROKE,
            rows: layout::SETTING_ROW,
        }
    });
}
