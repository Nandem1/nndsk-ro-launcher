use crate::application::Application;
use crate::host::AppHost;
use crate::models::{autobuff::AutobuffStatusEvent, server::ServerConfig};
use crate::tools::autobuff::start_session;
pub async fn start_autobuff(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    start_autobuff_locked(app, state, server).await
}

/// The caller holds `tool_lifecycle`.
pub(super) async fn start_autobuff_locked(
    app: AppHost,
    state: &Application,
    server: ServerConfig,
) -> Result<(), String> {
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
pub async fn stop_autobuff(state: &Application) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    state.autobuff.stop().await
}
pub fn update_autobuff_config(
    state: &Application,
    config: ro_tools_core::AutobuffConfig,
) -> Result<(), String> {
    config.validate().map_err(|e| e.to_string())?;
    state.autobuff.update_config(config)
}
pub fn get_autobuff_status(state: &Application) -> AutobuffStatusEvent {
    state.autobuff.status()
}
