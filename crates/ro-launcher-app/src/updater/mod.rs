//! Update state machine, the signed release channel and AppImage activation. The host only performs
//! the restart.

mod activate;
mod backend;
mod policy;
mod release;
mod session;

pub use activate::activate_appimage;
pub use backend::{BackendError, CheckOutcome, UpdateBackend, UpdateCandidate};
pub use release::ReleaseChannel;
pub use session::RelaunchAdmission;
pub(crate) use session::UpdateLease;

/// Starts the installed AppImage without anything that points into the mounted one, which is going
/// away together with this process.
pub fn relaunch_command(appimage: &std::path::Path) -> std::process::Command {
    let mut command = tokio::process::Command::new(appimage);
    crate::platform::sanitize_appimage_env(&mut command);
    command.into_std()
}

#[cfg(test)]
mod lifecycle_tests;
