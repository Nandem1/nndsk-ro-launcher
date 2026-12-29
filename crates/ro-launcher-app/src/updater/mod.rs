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
    // version would stay mounted for as long as the new one runs. Children do inherit it on purpose:
    // a supervisor runs from that mount and must be able to clean up if the launcher dies.
    if let Err(error) = close_descriptors_on_exec() {
        // Harmless next to not reopening the launcher.
        eprintln!("[ro-launcher] la versión anterior seguirá montada: {error}");
    }
    command.into_std().exec()
}

fn close_descriptors_on_exec() -> std::io::Result<()> {
    for entry in std::fs::read_dir("/proc/self/fd")? {
        let name = entry?.file_name();
        let Some(descriptor) = name.to_str().and_then(|name| name.parse::<i32>().ok()) else {
            continue;
        };
        if descriptor > 2 {
            // SAFETY: takes no pointers. One that closed meanwhile only yields EBADF.
            unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
        }
    }
    Ok(())
}

#[cfg(test)]
mod lifecycle_tests;
