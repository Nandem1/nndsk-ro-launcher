mod discover;
mod managed;
mod resolve;
mod wine_env;

pub use discover::discover_runners;
#[cfg(test)]
pub use managed::managed_runtime_ready;
#[cfg(all(test, feature = "real-runtime"))]
pub(crate) use managed::managed_runtime_ready_for_id;
#[cfg(test)]
pub(crate) use managed::managed_wine716_path;
pub(crate) use managed::{
    effective_runner, is_managed_wine, managed_proton_id_for_path, managed_proton_path_for_id,
    managed_proton_ready, managed_runner_for_path, managed_runner_path, SelectedRunner,
    LEGACY_MANAGED_RUNNER_ID, LOCAL_MANAGED_RUNNER_ID, MANAGED_DXVK_ID, MANAGED_WINE716_ID,
    MANAGED_WINE716_LABEL, PREVIOUS_MANAGED_RUNNER_ID,
};
pub use managed::{
    ensure_managed_dxvk, managed_dxvk_ready, managed_dxvk_root, managed_dxvk_source_digest_bytes,
    managed_proton_path, managed_umu_path, MANAGED_RUNNER_ID, MANAGED_RUNNER_LABEL,
};
pub(crate) use resolve::*;
pub(crate) use wine_env::*;
