#![allow(warnings, clippy::all, clippy::pedantic)]

include!(concat!(env!("OUT_DIR"), "/crate/src/lib.rs"));

extern crate self as inflect_llm;
/// The program with the language model.
#[path = "worker.rs"]
pub mod program;
