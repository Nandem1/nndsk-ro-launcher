//! One function per launcher operation. A host only adapts arguments and forwards the call.
//!
//! Añadir una operación nueva:
//! 1. Dominio reutilizable → `crates/ro-tools-*` (si aplica)
//! 2. Orquestación → `tools/<feature>/`
//! 3. Función pública aquí y su adaptador en el host (`src-tauri/src/commands/`)

mod autobuff;
mod autopot;
mod benchmarks;
mod combat;
mod deps;
mod installations;
mod launcher;
mod observations;
mod play;
mod prefix;
mod runners;
mod server_tools;
mod servers;
mod settings;
mod spammer;
mod storage;
mod updates;

pub use crate::tools::autopot::{
    DetectedNameAddress, LevelScanProgress, MapScanProgress, MemoryScanProgress,
};
pub use autobuff::*;
pub use autopot::*;
pub use benchmarks::*;
pub use combat::*;
pub use deps::*;
pub use installations::*;
pub use launcher::*;
pub use observations::*;
pub use play::{
    launch_prepared, prepare_play, rebuild_environment, repair_environment, PlayTarget, Preparation,
};
pub use prefix::*;
pub use runners::*;
pub use server_tools::*;
pub use servers::*;
pub use settings::*;
pub use spammer::*;
pub use storage::*;
pub use updates::*;
