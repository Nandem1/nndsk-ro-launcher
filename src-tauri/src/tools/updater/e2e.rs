//! Fixture-only driver for `scripts/updater-e2e.mjs`. The `updater-e2e` feature never ships:
//! `check-release-invariants.mjs` rejects it in every release path.
//!
//! It presses the same buttons a user would (check, install, relaunch) through the production
//! lease and backend, and appends what it saw to `RO_UPDATER_E2E_STATUS`.

// A release-profile binary with this driver needs explicit consent from the fixture script, so a
// stray `--features` cannot produce one.
#[cfg(not(debug_assertions))]
const _: () = assert!(
    option_env!("RO_UPDATER_E2E_FIXTURE").is_some(),
    "updater-e2e is only for scripts/updater-e2e.mjs"
);

use std::io::Write;
use std::sync::Arc;

use tauri::{AppHandle, Manager};

use super::{check_for_packaged_update, OfficialUpdaterBackend, UpdateLease};
use crate::models::update::UpdatePhase;
use crate::state::GameState;

fn record(app: &AppHandle, event: &str, detail: serde_json::Value) {
    let path = std::env::var_os("RO_UPDATER_E2E_STATUS").expect("status path checked at start");
    let line = serde_json::json!({
        "event": event,
        "detail": detail,
        "pid": std::process::id(),
        "packageVersion": app.package_info().version.to_string(),
    });
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open the e2e status file");
    writeln!(file, "{line}").expect("write the e2e status file");
}

/// Called after the service shutdown of `RunEvent::Exit`.
pub(crate) fn stopped(app: &AppHandle) {
    if std::env::var_os("RO_UPDATER_E2E_STATUS").is_some() {
        record(app, "stopped", serde_json::Value::Null);
    }
}

pub(crate) fn start(app: AppHandle) {
    if std::env::var_os("RO_UPDATER_E2E_STATUS").is_none() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // What the interface shows, next to the package version every event carries.
        let shown = app.state::<UpdateLease>().snapshot().await.current_version;
        record(&app, "started", shown.into());
        let code = match drive(&app).await {
            Ok(()) => 0,
            Err(error) => {
                record(&app, "failed", error.into());
                1
            }
        };
        app.exit(code);
    });
}

async fn drive(app: &AppHandle) -> Result<(), String> {
    let lease = app.state::<UpdateLease>();
    let backend = Arc::new(app.state::<OfficialUpdaterBackend>().inner().clone());
    let state = app.state::<GameState>();
    let checked = check_for_packaged_update(&lease, app, backend.clone()).await;
    record(app, "checked", serde_json::json!(checked.phase));
    match checked.phase {
        UpdatePhase::Current => return Ok(()),
        UpdatePhase::Available { .. } => {}
        other => return Err(format!("unexpected check result: {other:?}")),
    }
    let census_app = app.clone();
    let census = move || census_app.state::<GameState>().game.active_count();
    let installed = lease.install(Some(app.clone()), backend, census).await;
    record(app, "installed", serde_json::json!(installed.phase));
    // Only returns if the relaunch was refused.
    lease.relaunch(app, &state.game, &state.installations).await
}
