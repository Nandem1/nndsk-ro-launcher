use crate::host::AppHost;
use crate::tools::runners::SelectedRunner;

use super::host;

/// Provision only the effective runner. A Wine 7.16 override must not depend on
/// downloading or importing the product's Proton default.
pub(crate) async fn ensure_selected_runtime(
    app: &AppHost,
    server_runner: Option<&str>,
    default_runner: Option<&str>,
) -> Result<(), String> {
    let selected = SelectedRunner::new(server_runner, default_runner);
    if let Some(error) = host::host_blocker(&host::selection_checks(selected, false).await) {
        return Err(error);
    }
    selected.ensure(app).await
}

pub(crate) async fn ensure_selected_runtime_for_preparation(
    app: &AppHost,
    server_runner: Option<&str>,
    default_runner: Option<&str>,
) -> Result<(), String> {
    super::preflight_preparation(server_runner, default_runner).await?;
    SelectedRunner::new(server_runner, default_runner)
        .ensure(app)
        .await
}
