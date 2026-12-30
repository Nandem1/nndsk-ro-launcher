use std::path::Path;

use crate::tools::runtime;

pub fn count_runtime_observations() -> Result<usize, String> {
    runtime::count_observations()
}

pub fn export_runtime_observations(destination: &Path) -> Result<(), String> {
    runtime::export_observations(destination)
}

pub fn delete_runtime_observations() -> Result<(), String> {
    runtime::delete_observations()
}
