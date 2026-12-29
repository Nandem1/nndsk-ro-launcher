//! Infraestructura del launcher (Wine, paths, eventos).
//!
//! Dominio de tools (AutoPot, input) vive en [`crate::tools`] + crates `ro-tools-*`.

pub mod audio;
mod diagnostics;
mod events;
mod fs;
mod game_dir;
pub mod gecko;
mod instance;
mod json;
mod operation_lock;
mod paths;
pub(crate) mod pe;
mod prefix;
pub mod process;
mod runner;
mod servers;
mod settings;
mod system;
mod wine;

pub use diagnostics::{init_diagnostics, report};
pub use events::*;
pub use fs::*;
pub use game_dir::*;
pub use instance::*;
pub use json::*;
pub use operation_lock::*;
pub use paths::*;
pub use prefix::*;
pub use runner::*;
pub use servers::*;
pub use settings::*;
pub use system::*;
pub use wine::{ProcessEnv, *};

pub fn should_log_line(line: &str) -> bool {
    !line.contains("fixme:") && !line.contains("libEGL warning")
}

/// Repository root, for tests that need sidecars built by the workspace.
#[cfg(test)]
pub(crate) fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}
