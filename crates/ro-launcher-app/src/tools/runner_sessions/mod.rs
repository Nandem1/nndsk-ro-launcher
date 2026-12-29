//! Cliente Tokio del sidecar `ro-sessiond`.
//!
//! El supervisor es obligatorio para todas las operaciones de runners.

mod bootstrap;
mod client;
mod diagnostics;
mod exec;
mod game_process;
mod protocol;
mod registry;
pub(crate) use exec::{prefix_has_active_programs, wait_for_prefix_programs};

#[cfg(test)]
pub(crate) use client::workspace_debug_sessiond;
pub(crate) use diagnostics::{path_log_token, prefix_log_token};
pub(crate) use exec::RunnerCleanup;
pub use exec::{RunnerOperation, SpawnedRunner};
pub(crate) use game_process::{GameLaunchAdmission, GameProcessHandle, LaunchReservation};
pub use registry::{
    ClientRuntimeGuard, OperationLease, RunnerSessionRegistry, SessionError, SupervisedProcess,
};
