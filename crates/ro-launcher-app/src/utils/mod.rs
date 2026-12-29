//! Infraestructura sin dominio: archivos, JSON, bloqueos, rutas, diagnósticos y eventos.
//! No conoce runners, prefixes ni herramientas; eso vive en [`crate::tools`].

mod diagnostics;
mod events;
mod fs;
mod game_dir;
mod instance;
mod json;
mod operation_lock;
mod paths;
pub(crate) mod pe;
pub mod process;

pub use diagnostics::{init_diagnostics, report};
pub use events::*;
pub use fs::*;
pub use game_dir::*;
pub use instance::*;
pub use json::*;
pub use operation_lock::*;
pub use paths::*;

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
