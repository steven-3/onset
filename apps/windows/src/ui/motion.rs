//! Lets a part light up, sink and slide over a short time instead of at once.

use super::paint::Live;
use inflect_core::tokens::{duration_ms, motion};
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
struct Track {
    from: f32,
    to: f32,
    start: Duration,
    length: Duration,
}

impl Track {
    fn at(&self, now: Duration) -> f32 {
        let gone = now.saturating_sub(self.start).as_secs_f32();
        let t = (gone / self.length.as_secs_f32()).min(1.0);
        self.from + (self.to - self.from) * ease(t)
    }

    fn is_over(&self, now: Duration) -> bool {
        now >= self.start + self.length
    }
}

/// The shared curve of `design/tokens.toml`.
fn ease(t: f32) -> f32 {
    let along = |a: f64, b: f64, s: f32| {
        let (a, b, rest) = (a as f32, b as f32, 1.0 - s);
        3.0 * rest * rest * s * a + 3.0 * rest * s * s * b + s * s * s
    };
    // The curve gives time and progress for a parameter. Halving finds the one for this time.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if along(motion::CURVE_C1_X, motion::CURVE_C2_X, middle) < t {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(motion::CURVE_C1_Y, motion::CURVE_C2_Y, high)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum What {
    Hover,
    Press,
    On,
}

#[derive(Default)]
pub struct Motion {
    tracks: HashMap<(What, String), Track>,
    /// Windows' "Animation effects" are off: everything is where it ends at once.
    pub reduced: bool,
    pub now: Duration,
    /// The part the focus ring is around.
    pub ring: Option<String>,
}

impl Motion {
    fn go(&mut self, what: What, id: &str, to: f32, ms: u64) {
        let key = (what, id.to_owned());
        let from = self.tracks.get(&key).map_or(1.0 - to, |it| it.at(self.now));
        let length = Duration::from_millis(if self.reduced { 1 } else { ms });
        let track = Track {
            from,
            to,
            start: self.now,
            length,
        };
        self.tracks.insert(key, track);
    }

    pub fn set_hover(&mut self, id: &str, on: bool) {
        self.go(What::Hover, id, f32::from(on), duration_ms::POINTER);
    }

    pub fn set_press(&mut self, id: &str, on: bool) {
        self.go(What::Press, id, f32::from(on), duration_ms::POINTER);
    }

    pub fn switch(&mut self, id: &str, on: bool) {
        self.go(What::On, id, f32::from(on), duration_ms::CHANGE);
    }

    /// Moves on to `now` and returns whether anything still moves.
    pub fn advance(&mut self, now: Duration) -> bool {
        self.now = now;
        self.tracks.retain(|(what, _), track| {
            !track.is_over(now) || (*what != What::On && track.to > 0.0)
        });
        self.tracks.values().any(|track| !track.is_over(now))
    }

    fn at(&self, what: What, id: &str) -> Option<f32> {
        self.tracks
            .get(&(what, id.to_owned()))
            .map(|track| track.at(self.now))
    }
}

impl Live for Motion {
    fn hover(&self, id: &str) -> f32 {
        self.at(What::Hover, id).unwrap_or(0.0)
    }

    fn press(&self, id: &str) -> f32 {
        self.at(What::Press, id).unwrap_or(0.0)
    }

    fn on(&self, id: &str, on: bool) -> f32 {
        self.at(What::On, id).unwrap_or(f32::from(on))
    }

    fn focus(&self, id: &str) -> bool {
        !id.is_empty() && self.ring.as_deref() == Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. The curve does not start at nothing and end at all, or goes back on its way.
    // 2. A part that the pointer leaves halfway jumps to full first.
    // 3. A part that has arrived keeps the timer running, or forgets that the pointer is on it.
    // 4. With animations off, something still moves.

    #[test]
    fn the_curve_goes_from_nothing_to_all_without_turning_back() {
        assert!(ease(0.0) < 0.001);
        assert!(ease(1.0) > 0.999);
        let steps: Vec<f32> = (0..=20).map(|at| ease(at as f32 / 20.0)).collect();
        assert!(steps.windows(2).all(|two| two[0] <= two[1]), "{steps:?}");
    }

    #[test]
    fn a_part_goes_back_from_where_it_is_and_then_rests() {
        let ms = Duration::from_millis;
        let mut motion = Motion::default();
        motion.set_hover("copy", true);
        assert!(motion.advance(ms(30)));
        let halfway = Live::hover(&motion, "copy");
        assert!(halfway > 0.0 && halfway < 1.0, "{halfway}");

        motion.set_hover("copy", false);
        assert!((Live::hover(&motion, "copy") - halfway).abs() < 0.001);
        assert!(!motion.advance(ms(30 + duration_ms::POINTER)));
        assert_eq!(Live::hover(&motion, "copy"), 0.0);

        motion.set_hover("copy", true);
        assert!(!motion.advance(ms(1000)));
        assert!(
            Live::hover(&motion, "copy") > 0.999,
            "still under the pointer"
        );
    }

    #[test]
    fn nothing_moves_when_windows_says_so() {
        let mut motion = Motion {
            reduced: true,
            ..Motion::default()
        };
        motion.switch("sounds", true);
        motion.set_press("copy", true);
        assert!(!motion.advance(Duration::from_millis(1)));
        assert_eq!(motion.on("sounds", true), 1.0);
        assert_eq!(motion.press("copy"), 1.0);
    }
}
