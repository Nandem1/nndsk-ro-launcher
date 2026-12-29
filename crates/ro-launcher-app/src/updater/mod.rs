//! Update state machine and AppImage activation. The host supplies the [`UpdateBackend`] that
//! downloads and verifies signatures, and performs the restart.

mod activate;
mod backend;
mod policy;
mod session;

pub use activate::activate_appimage;
pub use backend::{BackendError, CheckOutcome, UpdateBackend, UpdateCandidate};
pub use session::RelaunchAdmission;
pub(crate) use session::UpdateLease;

#[cfg(test)]
mod lifecycle_tests;
