//! Read-only assessment and preparation preconditions. Runtime identity and mutation
//! remain owned by runtime, artifacts, prefix and runner_sessions.
mod assessment;
mod guidance;
pub(crate) mod host;
mod preparation;

use crate::tools::runners::SelectedRunner;

pub(crate) use assessment::{assess, preparation_only};
pub(crate) use preparation::{ensure_selected_runtime, ensure_selected_runtime_for_preparation};

pub(crate) async fn preflight_preparation(
    server_runner: Option<&str>,
    default_runner: Option<&str>,
) -> Result<(), String> {
    let selected = SelectedRunner::new(server_runner, default_runner);
    match host::host_blocker(&host::selection_checks(selected, true).await) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
