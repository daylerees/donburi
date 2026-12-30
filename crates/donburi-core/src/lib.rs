//! Donburi's formats, checks, documentation and switching, shared by the CLI and the GUI.

pub mod activation;
pub mod adapter;
pub mod appearance;
pub mod archive;
pub mod check;
pub mod common;
pub mod convert;
pub mod details;
pub mod docs;
pub mod export;
mod git;
pub mod login;
pub mod manifest;
pub mod packages;
pub mod pantry;
pub mod photo;
pub mod privacy;
pub mod session;
pub mod shelve;
pub mod source;
pub mod starter;
pub mod store;
pub mod switch;
pub mod update;

/// The package and adapter format version this build understands.
pub const FORMAT: u32 = 1;
