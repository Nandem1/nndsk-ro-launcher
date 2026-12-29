use crate::host::AppHost;

use crate::application::Application;
use crate::models::game_client::GameClientSnapshot;
use crate::models::launch::LaunchValues;
use crate::models::server::ServerConfig;
use crate::tools::launcher;

pub async fn launch_game(
    app: AppHost,
    state: &Application,
    client_id: String,
    server: ServerConfig,
    runner: Option<String>,
    launch_values: Option<LaunchValues>,
) -> Result<GameClientSnapshot, String> {
    server.validate_executable_available()?;
    let tool_lifecycle = state.tool_lifecycle.lock().await;
    let had_clients = state.game.active_count()? > 0;
    let reservation =
        state
            .game
            .begin_launch(client_id.clone(), server.id.clone(), server.name.clone())?;
    let _pending_launch = state.game.guard_pending_launch(reservation);
    if had_clients {
        if let Err(error) = launcher::stop_tools_for_additional_client(state.combat_tools()).await {
            return Err(format!(
                "No se pudieron detener las herramientas antes de abrir otro cliente: {error}"
            ));
        }
    }
    drop(tool_lifecycle);
    launcher::launch_game(
        app,
        state.game.clone(),
        reservation,
        launcher::LaunchTools {
            tool_lifecycle: &state.tool_lifecycle,
            autopot: &state.autopot,
            autobuff: &state.autobuff,
            spammer: &state.spammer,
            input: &state.input,
            presence: &state.presence,
            sessions: &state.sessions,
            memory: &state.memory,
        },
        client_id,
        server,
        runner,
        launch_values.unwrap_or_default(),
    )
    .await
}

pub async fn stop_game(state: &Application, client_id: String) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    launcher::stop_game(&state.game, state.combat_tools(), &client_id).await
}

pub async fn stop_all_games(state: &Application) -> Result<(), String> {
    let _tool_lifecycle = state.tool_lifecycle.lock().await;
    launcher::stop_all_games(&state.game, state.combat_tools()).await
}

pub fn list_game_clients(state: &Application) -> Result<Vec<GameClientSnapshot>, String> {
    state.game.snapshots()
}
