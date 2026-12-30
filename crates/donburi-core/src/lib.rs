//! The formats Donburi reads, how it checks them, and the documentation made from them.

pub mod adapter;
pub mod check;
pub mod common;
pub mod docs;
pub mod manifest;

/// The package and adapter format version this build understands.
pub const FORMAT: u32 = 1;
