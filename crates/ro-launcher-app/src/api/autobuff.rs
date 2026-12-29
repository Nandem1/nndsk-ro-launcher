use crate::host::AppHost;
use crate::models::{autobuff::AutobuffStatusEvent, server::ServerConfig};
use crate::state::GameState;
use crate::tools::autobuff::start_session;
pub async fn start_autobuff(
    app: AppHost,
    state: &GameState,
    server: ServerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    server.validate_executable_available()?;
    state.game.sole_running_pid_for(&server.id)?;
    start_session(
        app,
        &state.autobuff,
        state.input.clone(),
        &state.game,
        &state.memory,
        server,
    )
    .await
}
pub async fn stop_autobuff(state: &GameState) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    state.autobuff.stop().await
}
pub fn update_autobuff_config(
    state: &GameState,
    config: ro_tools_core::AutobuffConfig,
) -> Result<(), String> {
    config.validate().map_err(|e| e.to_string())?;
    state.autobuff.update_config(config)
}
pub fn get_autobuff_status(state: &GameState) -> AutobuffStatusEvent {
    state.autobuff.status()
}
