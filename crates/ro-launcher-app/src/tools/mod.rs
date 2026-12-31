//! Servicios de aplicación del launcher.
//!
//! Regla: toda feature con lógica de negocio vive aquí; `api/` es lo único que ven los hosts.
//!
//! Capas, de abajo arriba:
//! - `ro-tools-core` / `ro-tools-linux` — dominio puro + adaptadores OS (game tools)
//! - `platform`, `models`, `host`, `utils` — base sin conocimiento de features
//! - `storage` y `tools/*` — documentos y orquestación por feature
//! - `application` — único dueño del estado vivo
//! - `api/*` — una función pública por operación
//!
//! `tests/architecture.rs` comprueba las dependencias prohibidas y los ciclos.
//!
//! Añadir una feature nueva:
//! 1. Dominio reutilizable → `crates/ro-tools-*` (si aplica)
//! 2. Orquestación → `tools/<feature>/session.rs` (+ módulos internos)
//! 3. Operación → `api/<feature>.rs` + su uso en `crates/ro-launcher-desktop`

pub(crate) mod artifacts;
pub mod autobuff;
pub mod autopot;
pub mod deps;
pub(crate) mod environment;
pub(crate) mod gepard;
pub mod input;
pub mod installations;
pub mod launcher;
pub mod memory_sessions;
pub mod prefix;
pub(crate) mod prefix_store;
pub(crate) mod prefix_usage;
pub mod presence;
pub mod runner_sessions;
pub mod runners;
pub(crate) mod runtime;
pub mod server_tools;
pub mod session;
pub mod spammer;
