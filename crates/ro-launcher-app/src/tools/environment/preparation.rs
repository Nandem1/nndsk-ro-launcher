use crate::host::AppHost;
use crate::tools::runners::{ensure_runtime_requirement, selected_runtime_requirement};

use super::host;

/// Provision only the effective runner. A Wine 7.16 override must not depend on
/// downloading or importing the product's Proton default.
pub(crate) async fn ensure_selected_runtime(
    app: &AppHost,
    server_runner: Option<&str>,
    default_runner: Option<&str>,
) -> Result<(), String> {
    let mut checks = host::host_checks(
        host::selection_uses_proton(server_runner, default_runner),
        false,
    )
    .await;
    checks.extend(host::selected_wine716_loader_check(
        host::selection_uses_managed_wine716(server_runner, default_runner),
    ));
    if let Some(error) = host::host_blocker(&checks) {
        return Err(error);
    }
    ensure_runtime_requirement(
        app,
        selected_runtime_requirement(server_runner, default_runner),
    )
    .await
}

pub(crate) async fn ensure_selected_runtime_for_preparation(
    app: &AppHost,
    server_runner: Option<&str>,
    default_runner: Option<&str>,
) -> Result<(), String> {
    super::preflight_preparation(server_runner, default_runner).await?;
    ensure_runtime_requirement(
        app,
        selected_runtime_requirement(server_runner, default_runner),
    )
    .await
}
