//! Servicios de aplicación del launcher.
//!
//! Regla: toda feature con lógica de negocio vive aquí; `api/` es lo único que ven los hosts.
//!
//! Capas:
//! - `ro-tools-core` / `ro-tools-linux` — dominio puro + adaptadores OS (game tools)
//! - `tools/*` — orquestación por feature
//! - `utils/*` — infra compartida (Wine, paths, eventos, JSON)
//! - `api/*` — una función pública por operación
//!
//! Añadir una feature nueva:
//! 1. Dominio reutilizable → `crates/ro-tools-*` (si aplica)
//! 2. Orquestación → `tools/<feature>/session.rs` (+ módulos internos)
//! 3. Operación → `api/<feature>.rs` + comando en `src-tauri/src/commands/`

pub(crate) mod artifacts;
pub mod autobuff;
pub mod autopot;
pub mod deps;
pub(crate) mod environment;
pub mod input;
pub mod installations;
pub mod launcher;
pub mod memory_sessions;
pub mod prefix;
pub mod presence;
pub mod runner_sessions;
pub mod runners;
pub(crate) mod runtime;
pub mod server_tools;
pub mod session;
pub mod spammer;
