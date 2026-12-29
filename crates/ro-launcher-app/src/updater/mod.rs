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

/// Turns this process into the installed AppImage; only returns if that failed. Whoever started the
/// launcher keeps following the same process.
pub fn relaunch(appimage: &std::path::Path) -> std::io::Error {
    use std::os::unix::process::CommandExt;

    let mut command = tokio::process::Command::new(appimage);
    // Nothing may point into the mounted AppImage, which is going away.
    crate::platform::sanitize_appimage_env(&mut command);
    // The AppImage runtime leaves a descriptor open to keep its mount alive. Handed over, the old
    // version would stay mounted for as long as the new one runs.
    let marked = unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3,
            libc::c_uint::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    };
    if marked != 0 {
        eprintln!(
            "[ro-launcher] la versión anterior seguirá montada: {}",
            std::io::Error::last_os_error()
        );
    }
    command.into_std().exec()
}

#[cfg(test)]
mod lifecycle_tests;
