use std::sync::Arc;

use ro_launcher_app::api;
use ro_launcher_app::models::update::UpdateSnapshot;
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;
use crate::updater::{relaunch, OfficialUpdaterBackend};

#[tauri::command]
pub async fn get_update_snapshot(state: State<'_, Application>) -> Result<UpdateSnapshot, String> {
    Ok(api::update_snapshot(&state).await)
}

#[tauri::command]
pub async fn check_for_update(
    app: AppHandle,
    state: State<'_, Application>,
    backend: State<'_, OfficialUpdaterBackend>,
) -> Result<UpdateSnapshot, String> {
    Ok(api::check_for_update(host(app), &state, Arc::new(backend.inner().clone())).await)
}

#[tauri::command]
pub async fn install_checked_update(
    app: AppHandle,
    state: State<'_, Application>,
    backend: State<'_, OfficialUpdaterBackend>,
) -> Result<UpdateSnapshot, String> {
    Ok(api::install_checked_update(host(app), &state, Arc::new(backend.inner().clone())).await)
}

#[tauri::command]
pub async fn relaunch_updated_app(
    app: AppHandle,
    state: State<'_, Application>,
) -> Result<(), String> {
    relaunch(&app, &state).await
}

#[cfg(test)]
mod tests {
    /// Commands accept only AppHandle / State — no endpoint, pubkey, URL, or signature args.
    #[test]
    fn production_commands_have_no_transport_inputs() {
        let source = include_str!("updater.rs");
        let production = source
            .split("#[cfg(test)]")
            .next()
            .expect("production command source");
        for command in [
            "get_update_snapshot",
            "check_for_update",
            "install_checked_update",
            "relaunch_updated_app",
        ] {
            assert!(production.contains(command), "missing command {command}");
        }
        assert!(!production.contains("endpoint"));
        assert!(!production.contains("pubkey"));
        assert!(!production.contains("signature"));
        assert!(!production.contains("CheckOptions"));
        assert!(!production.contains("proxy"));
        assert!(!production.contains("headers"));
    }
}
