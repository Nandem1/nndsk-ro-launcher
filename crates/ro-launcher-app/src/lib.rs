//! Launcher backend: servers, prefixes, runners, game sessions, tools and the update state machine.
//!
//! This crate must not depend on a UI toolkit. A desktop host implements [`host::HostAdapter`] and
//! calls [`api`]; `src-tauri` is the only host today. `tools` and `utils` stay private so the
//! compiler keeps reporting code that no operation reaches.

pub mod api;
mod application;
pub mod host;
pub mod models;
mod platform;
mod storage;
mod tools;
pub mod updater;
mod utils;

pub use application::Application;
pub use utils::{app_data_dir, init_diagnostics, with_desktop_instance};
