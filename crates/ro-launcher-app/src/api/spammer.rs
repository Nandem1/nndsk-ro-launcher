use crate::host::AppHost;

use crate::application::Application;
use crate::models::server::ServerConfig;
use crate::models::spammer::SpammerStatusEvent;
use crate::tools::spammer::start_session;

pub async fn start_spammer(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    start_spammer_locked(app, state, server).await
}

/// The caller holds `tool_lifecycle`.
pub(super) async fn start_spammer_locked(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
    server.validate()?;
    state.game.sole_running_pid_for(&server.id)?;

    start_session(
        app,
        &state.spammer,
        state.input.clone(),
        server.spammer.clone(),
    )
    .await
}

pub async fn stop_spammer(state: &Application) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    state.spammer.stop().await
}

/// Config change = restart completo (no hay canal live; ro-inputd es stateless en config).
pub async fn update_spammer_config(
    app: AppHost,
    state: &Application,
    config: ro_tools_core::SpammerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    // Checked under the lock: a change that arrives after the player switched it off must not
    // switch it on again.
    if !state.spammer.is_running().await {
        return Ok(());
    }
    state.game.sole_running_pid()?;

    start_session(app, &state.spammer, state.input.clone(), config).await
}

pub fn get_spammer_status(state: &Application) -> SpammerStatusEvent {
    state.spammer.status()
}
