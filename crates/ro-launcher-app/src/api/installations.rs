use crate::application::Application;
use crate::host::AppHost;
use crate::models::installation::{CreateInstallation, InstallationDraft};
use crate::models::server::ServerConfig;
use crate::tools::installations;

pub fn list_installations(state: &Application) -> Result<Vec<InstallationDraft>, String> {
    state.installations.list()
}

pub fn create_installation(
    state: &Application,
    input: CreateInstallation,
) -> Result<InstallationDraft, String> {
    state.installations.create(input)
}

pub fn start_installation(
    app: AppHost,
    state: &Application,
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

pub fn cancel_installation(state: &Application, id: String) -> Result<InstallationDraft, String> {
    state.installations.cancel(&id)
}

pub fn scan_installation_candidates(
    state: &Application,
    id: String,
) -> Result<Vec<String>, String> {
    installations::scan_candidates(&state.installations, &id)
}

pub async fn confirm_installation(
    state: &Application,
    id: String,
    executable_path: String,
    patcher_path: Option<String>,
) -> Result<ServerConfig, String> {
    installations::confirm(
        &state.installations,
        &state.servers,
        &state.notices,
        &id,
        executable_path,
        patcher_path,
    )
    .await
}
