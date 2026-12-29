use ro_launcher_app::api;
use ro_launcher_app::models::benchmark::{
    BenchmarkComparisonIpc, BenchmarkExportResultIpc, BenchmarkRunSummaryIpc,
    CompareRuntimeBenchmarksIpc, StartRuntimeBenchmarkRunIpc,
};
use ro_launcher_app::Application;
use tauri::{AppHandle, State};

use crate::host::host;

#[tauri::command]
pub async fn start_runtime_benchmark_run(
    app: AppHandle,
    state: State<'_, Application>,
    input: StartRuntimeBenchmarkRunIpc,
) -> Result<BenchmarkRunSummaryIpc, String> {
    api::start_runtime_benchmark_run(host(app), &state, input).await
}

#[tauri::command]
pub async fn begin_runtime_benchmark_capture(
    state: State<'_, Application>,
    run_id: String,
) -> Result<BenchmarkRunSummaryIpc, String> {
    api::begin_runtime_benchmark_capture(&state, run_id).await
}

#[tauri::command]
pub async fn finish_runtime_benchmark_capture(
    state: State<'_, Application>,
    run_id: String,
) -> Result<BenchmarkRunSummaryIpc, String> {
    api::finish_runtime_benchmark_capture(&state, run_id).await
}

#[tauri::command]
pub fn import_runtime_benchmark_samples(
    run_id: String,
    csv_path: String,
) -> Result<BenchmarkRunSummaryIpc, String> {
    api::import_runtime_benchmark_samples(run_id, csv_path)
}

#[tauri::command]
pub fn set_runtime_benchmark_visual_check(
    run_id: String,
    status: String,
) -> Result<BenchmarkRunSummaryIpc, String> {
    api::set_runtime_benchmark_visual_check(run_id, status)
}

#[tauri::command]
pub fn list_runtime_benchmarks() -> Result<Vec<BenchmarkRunSummaryIpc>, String> {
    api::list_runtime_benchmarks()
}

#[tauri::command]
pub fn compare_runtime_benchmarks(
    input: CompareRuntimeBenchmarksIpc,
) -> Result<BenchmarkComparisonIpc, String> {
    api::compare_runtime_benchmarks(input)
}

#[tauri::command]
pub fn export_runtime_benchmarks(
    dest_path: String,
    run_ids: Vec<String>,
) -> Result<BenchmarkExportResultIpc, String> {
    api::export_runtime_benchmarks(dest_path, run_ids)
}

#[tauri::command]
pub fn export_runtime_benchmark_comparison(
    dest_path: String,
    input: CompareRuntimeBenchmarksIpc,
) -> Result<BenchmarkExportResultIpc, String> {
    api::export_runtime_benchmark_comparison(dest_path, input)
}

#[tauri::command]
pub fn delete_runtime_benchmarks() -> Result<(), String> {
    api::delete_runtime_benchmarks()
}
