//! Where the window was, for the next time it opens.

use inflect_core::tokens::layout;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::{fs, io};

/// The corner is in pixels of the screens together. The size is in pixels at 100%, so
/// that it is as large on a screen of another density.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// Pixels of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Place {
    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        fs::write(path, serde_json::to_vec(self)?)
    }
}

/// The window's place on a screen with `work` free for windows. The first time, it goes in the
/// middle.
pub fn on_screen(last: Option<Place>, work: Area, scale: f32) -> Area {
    let size = last.map_or((layout::WINDOW_WIDTH, layout::WINDOW_HEIGHT), |it| {
        (it.width, it.height)
    });
    // `max` also turns a size that is no number into the least one.
    let side = |size: f32, least: f32, most: i32| ((size.max(least) * scale) as i32).min(most);
    let w = side(size.0, layout::WINDOW_MIN_WIDTH, work.w);
    let h = side(size.1, layout::WINDOW_MIN_HEIGHT, work.h);
    let (x, y) = match last {
        Some(last) => (
            last.x.clamp(work.x, work.x + work.w - w),
            last.y.clamp(work.y, work.y + work.h - h),
        ),
        None => (work.x + (work.w - w) / 2, work.y + (work.h - h) / 2),
    };
    Area { x, y, w, h }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Failure modes covered:
    // 1. The window opens on a screen that is gone, or larger than the one that is there.
    // 2. A window sized on a dense screen comes back at another size on one that is not.
    // 3. A damaged file keeps the window from opening.

    const WORK: Area = Area {
        x: 0,
        y: 0,
        w: 1920,
        h: 1040,
    };

    #[test]
    fn the_first_time_it_is_in_the_middle_at_its_own_size() {
        let place = on_screen(None, WORK, 1.0);
        assert_eq!((place.w, place.h), (1040, 700));
        assert_eq!((place.x, place.y), (440, 170));
    }

    #[test]
    fn it_comes_back_whole_from_a_screen_that_is_gone() {
        let last = Place {
            x: 5000,
            y: -900,
            width: 1100.0,
            height: 4000.0,
            maximized: false,
        };
        let place = on_screen(Some(last), WORK, 1.5);
        assert_eq!((place.w, place.h), (1650, 1040));
        assert_eq!((place.x, place.y), (270, 0));
    }

    #[test]
    fn a_damaged_file_is_the_first_time_again() {
        let path = std::env::temp_dir().join(format!("onset-place-{}.json", std::process::id()));
        let place = Place {
            x: -8,
            y: 20,
            width: 900.0,
            height: 600.0,
            maximized: true,
        };
        place.save(&path).unwrap();
        assert_eq!(Place::load(&path), Some(place));
        fs::write(&path, "{\"x\": 1").unwrap();
        assert_eq!(Place::load(&path), None);
        fs::remove_file(&path).unwrap();
        assert_eq!(Place::load(&path), None);
    }
}
