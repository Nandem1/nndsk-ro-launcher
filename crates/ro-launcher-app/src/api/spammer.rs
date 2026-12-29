use crate::host::AppHost;

use crate::models::server::ServerConfig;
use crate::models::spammer::SpammerStatusEvent;
use crate::state::GameState;
use crate::tools::spammer::start_session;

pub async fn start_spammer(
    app: AppHost,
    state: &GameState,
    server: ServerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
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

pub async fn stop_spammer(state: &GameState) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    state.spammer.stop().await
}

/// Config change = restart completo (no hay canal live; ro-inputd es stateless en config).
pub async fn update_spammer_config(
    app: AppHost,
    state: &GameState,
    config: ro_tools_core::SpammerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    state.game.sole_running_pid()?;

    start_session(app, &state.spammer, state.input.clone(), config).await
}

pub fn get_spammer_status(state: &GameState) -> SpammerStatusEvent {
    state.spammer.status()
}
