//! FileForge conversion engine.
//!
//! Everything runs locally. The engine is UI-agnostic: the Flutter app talks to it
//! through the small C ABI in [`ffi`], the CLI (`fileforge-cli`) through [`jobs`].
//! Requests and replies are JSON so the ABI stays tiny and stable.

pub mod calls;
pub mod cloud;
pub mod config;
pub mod ffi;
pub mod jobs;
pub mod ops;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
