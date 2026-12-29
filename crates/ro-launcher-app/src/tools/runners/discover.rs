use crate::models::runner::RunnerInfo;
use crate::tools::artifacts::catalog_descriptor;
use crate::tools::runners::{
    managed_runner_path, MANAGED_RUNNER_ID, MANAGED_RUNNER_LABEL, MANAGED_WINE716_ID,
    MANAGED_WINE716_LABEL,
};

/// Only the two supported products are offered, even before their on-demand download. The catalog
/// also keeps older builds, which stay usable where they were already selected.
const OFFERED: [(&str, &str); 2] = [
    (MANAGED_RUNNER_ID, MANAGED_RUNNER_LABEL),
    (MANAGED_WINE716_ID, MANAGED_WINE716_LABEL),
];

/// Saved paths outside this list remain untouched and can still be resolved for existing
/// sessions/prefixes; discovery does not advertise arbitrary system Wine or Steam Proton builds.
pub fn discover_runners() -> Result<Vec<RunnerInfo>, String> {
    OFFERED
        .iter()
        .map(|(id, name)| {
            let path = catalog_descriptor(id)
                .and_then(managed_runner_path)
                .ok_or_else(|| format!("El runner {id} no está en el catálogo"))?;
            Ok(RunnerInfo {
                id: id.to_string(),
                name: name.to_string(),
                path: path.to_string_lossy().to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::runners::{managed_proton_path, managed_wine716_path};

    #[test]
    fn offers_exactly_the_two_supported_runners_regardless_of_installed_externals() {
        let runners = discover_runners().unwrap();
        assert_eq!(runners.len(), 2);
        assert_eq!(runners[0].id, MANAGED_RUNNER_ID);
        assert_eq!(runners[0].path, managed_proton_path().to_string_lossy());
        assert_eq!(runners[1].id, MANAGED_WINE716_ID);
        assert_eq!(runners[1].path, managed_wine716_path().to_string_lossy());
        assert_ne!(runners[0].path, runners[1].path);
    }
}
