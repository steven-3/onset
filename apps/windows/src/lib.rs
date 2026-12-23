//! The recording bar uses the same premultiplied RGBA surface on every platform.

mod draw;
pub mod first_run;
pub mod level;
pub mod menu_reader;
pub mod model_setup;
pub mod model_thread;
pub mod observer;
pub mod presenter;
pub mod recent;
pub mod settings_menu;
pub mod sounds;
mod text;
pub mod tray_model;
pub mod ui;
pub mod update_model;
pub mod updater;

pub use draw::{draw, draw_pitch_icon};
pub use inflect_core::{PermissionKind, RecordingTrigger};
use std::collections::VecDeque;
use tiny_skia::{IntRect, Pixmap};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Theme {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Transcribing,
    Rewriting,
    Inserting,
    Copying,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BarState {
    Hint(String),
    Recording {
        trigger: RecordingTrigger,
        seconds: u32,
        levels: Levels,
    },
    Working(Stage),
    Inserted(Option<String>),
    Copied,
    Permission(PermissionKind),
    /// Onset has no speech model, and what to do about it.
    NoModel(String),
    /// Something that goes on by itself, such as a download.
    Notice(String),
    Error(String),
}

/// Oldest sample first. An empty history means the microphone hasn't reported yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Levels(VecDeque<f32>);

impl Levels {
    const COUNT: usize = 33;

    /// Append one normalized microphone level, including silence (0).
    pub fn push(&mut self, level: f32) {
        if self.0.len() == Self::COUNT {
            self.0.pop_front();
        }
        self.0.push_back(if level.is_finite() {
            level.clamp(0.0, 1.0)
        } else {
            0.0
        });
    }
}

pub struct Frame {
    pub pixels: Pixmap,
    /// The only interactive bounds in the image, in physical pixels.
    pub stop: Option<IntRect>,
}

#[cfg(windows)]
mod app;
#[cfg(windows)]
mod dialogs;
#[cfg(windows)]
mod menu_lists;
#[cfg(windows)]
mod model_work;
#[cfg(windows)]
mod process;
#[cfg(windows)]
mod recent_source;
#[cfg(windows)]
mod shutdown;
#[cfg(windows)]
mod sign_in;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod update_work;
#[cfg(windows)]
mod win_sounds;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use app::run as run_app;
#[cfg(windows)]
pub use window::RecordingBar;
/// For the examples the Wine check runs only.
#[cfg(all(windows, feature = "test-updates"))]
pub use {app::Sources, app::run_with as run_app_with, update_work::UpdateSource};
