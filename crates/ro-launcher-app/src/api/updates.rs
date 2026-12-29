use std::sync::Arc;

use crate::application::Application;
use crate::host::AppHost;
use crate::models::update::UpdateSnapshot;
use crate::updater::{RelaunchAdmission, UpdateBackend};

pub async fn update_snapshot(state: &Application) -> UpdateSnapshot {
    state.updates.snapshot().await
}

/// An unpackaged process reports itself as such and never reaches `backend`.
pub async fn check_for_update(
    app: AppHost,
    state: &Application,
    backend: Arc<dyn UpdateBackend>,
) -> UpdateSnapshot {
    state.updates.check(Some(app), backend).await
}

/// Refuses while a client is launching or running, before and after the download.
pub async fn install_checked_update(
    app: AppHost,
    state: &Application,
    backend: Arc<dyn UpdateBackend>,
) -> UpdateSnapshot {
    let game = state.game.clone();
    state
        .updates
        .install(Some(app), backend, move || game.active_count())
        .await
}

/// Blocks new games and installations. The host keeps it alive while it restarts the process.
pub async fn reserve_relaunch(state: &Application) -> Result<RelaunchAdmission, String> {
    state
        .updates
        .reserve_relaunch(&state.game, &state.installations)
        .await
}
