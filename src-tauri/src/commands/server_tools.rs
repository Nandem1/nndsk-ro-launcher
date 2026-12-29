use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::{
    InstallDgVoodooResult, ServerToolsStatus, UninstallDgVoodooResult,
};
use ro_launcher_app::models::tool_kind::ToolKind;
use ro_launcher_app::state::GameState;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn scan_server_tools(
    app: AppHandle,
    server: ServerConfig,
) -> Result<ServerToolsStatus, String> {
    api::scan_server_tools(host(app), server).await
}

#[tauri::command]
pub async fn install_dgvoodoo(
    app: AppHandle,
    server: ServerConfig,
) -> Result<InstallDgVoodooResult, String> {
    api::install_dgvoodoo(host(app), server).await
}

#[tauri::command]
pub async fn uninstall_dgvoodoo(
    app: AppHandle,
    server: ServerConfig,
) -> Result<UninstallDgVoodooResult, String> {
    api::uninstall_dgvoodoo(host(app), server).await
}

#[tauri::command]
pub async fn launch_server_tool(
    app: AppHandle,
    state: State<'_, GameState>,
    server: ServerConfig,
    tool: ToolKind,
    runner: Option<String>,
) -> Result<(), String> {
    api::launch_server_tool(host(app), &state, server, tool, runner).await
}
