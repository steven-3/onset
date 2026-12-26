//! The Onset window: its pages, and the parts that every page is made of.
//!
//! - `model.rs` holds what the window shows and what each press does. No Win32, no drawing.
//! - `frame.rs` and one file for each page turn the model into a tree of `kit.rs` parts.
//! - `node.rs` lays the tree out and `paint.rs` draws it on a `Canvas`.
//! - `window.rs` is the Win32 window on a thread of its own, so that neither a menu nor a slow
//!   page can hold up the recording bar.
//!
//! What a page changes goes through `edit.rs`, or to the tray's thread as a `WindowCommand`.
//!
//! To add a page: a variant of `Page` with its name and symbol, a file with a `view`, and the
//! `Msg` and `Effect` it needs.

pub mod canvas;
pub mod edit;
mod frame;
mod history;
pub mod host;
pub mod icons;
#[cfg(any(windows, test))]
mod kept_texts;
mod kit;
pub mod model;
mod models;
pub mod modes;
#[cfg(any(windows, test))]
mod motion;
pub mod node;
pub mod paint;
#[cfg(not(windows))]
pub mod picture;
#[cfg(any(windows, test))]
mod place;
pub mod services;
mod settings;
pub mod vocabulary;

#[cfg(windows)]
mod access;
#[cfg(windows)]
mod app_icon;
#[cfg(windows)]
mod direct2d;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod text_field;
#[cfg(windows)]
pub mod window;
#[cfg(windows)]
mod work;

#[cfg(test)]
mod tests;

pub use frame::{Clock, view};
