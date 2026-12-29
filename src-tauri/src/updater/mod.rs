//! Tauri side of the updater: the official plugin as backend, and the process restart.
//! The state machine lives in `ro_launcher_app::updater`.

mod backend;
#[cfg(feature = "updater-e2e")]
pub(crate) mod e2e;
mod policy;

pub use backend::OfficialUpdaterBackend;
pub(crate) use policy::packaged_appimage;

use ro_launcher_app::state::GameState;
use ro_launcher_app::updater::UpdateLease;
use tauri::AppHandle;

pub async fn relaunch(
    app: &AppHandle,
    lease: &UpdateLease,
    state: &GameState,
) -> Result<(), String> {
    let _admission = lease.reserve_relaunch(state).await?;
    // Tauri 2.11.2 AppHandle::restart -> !. This async command runs off the
    // event-loop thread: request_exit delivers RunEvent::Exit for actual cleanup.
    // Keep both guards alive until exit; unwinding drops them and rolls back.
    app.restart();
}

#[cfg(all(test, target_os = "linux"))]
mod qualification_tests;
