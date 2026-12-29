use crate::host::AppHost;
use crate::{
    models::{
        installation::{CreateInstallation, InstallationDraft},
        server::ServerConfig,
    },
    state::{GameState, ServerRepository, StorageNotices},
    tools::installations,
};

pub fn list_installations(state: &GameState) -> Result<Vec<InstallationDraft>, String> {
    state.installations.list()
}

pub fn create_installation(
    state: &GameState,
    input: CreateInstallation,
) -> Result<InstallationDraft, String> {
    state.installations.create(input)
}

pub fn start_installation(
    app: AppHost,
    state: &GameState,
    id: String,
) -> Result<InstallationDraft, String> {
    installations::start(
        state.installations.clone(),
        app,
        state.game.clone(),
        state.sessions.clone(),
        &id,
    )
}

pub fn cancel_installation(state: &GameState, id: String) -> Result<InstallationDraft, String> {
    state.installations.cancel(&id)
}

pub fn scan_installation_candidates(state: &GameState, id: String) -> Result<Vec<String>, String> {
    installations::scan_candidates(&state.installations, &id)
}

pub async fn confirm_installation(
    state: &GameState,
    servers: &ServerRepository,
    notices: &StorageNotices,
    id: String,
    executable_path: String,
    patcher_path: Option<String>,
) -> Result<ServerConfig, String> {
    installations::confirm(
        &state.installations,
        servers,
        notices,
        &id,
        executable_path,
        patcher_path,
    )
    .await
}
