//! Donburi's formats, checks, documentation and switching, shared by the CLI and the GUI.

pub mod adapter;
pub mod check;
pub mod common;
pub mod docs;
pub mod manifest;
pub mod store;
pub mod switch;

/// The package and adapter format version this build understands.
pub const FORMAT: u32 = 1;
