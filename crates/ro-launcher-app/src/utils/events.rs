use crate::host::{AppEvent, AppHost, LogEvent};
use crate::models::progress::ProgressEvent;

tokio::task_local! {
    pub(crate) static PROGRESS_OPERATION_ID: Option<String>;
}

fn progress_owner() -> Option<String> {
    PROGRESS_OPERATION_ID.try_with(Clone::clone).ok().flatten()
}

/// Runs work in a task of its own that still reports progress for whoever asked: a new task does
/// not inherit that.
pub(crate) fn spawn_reporting<F>(work: F) -> tokio::task::JoinHandle<F::Output>
where
    F: std::future::Future<Output: Send> + Send + 'static,
{
    tokio::spawn(PROGRESS_OPERATION_ID.scope(progress_owner(), work))
}

pub fn emit_log(app: &AppHost, line: impl Into<String>) {
    app.emit(AppEvent::Log(LogEvent { line: line.into() }));
}

pub fn emit_log_opt(app: Option<&AppHost>, line: impl Into<String>) {
    if let Some(app) = app {
        emit_log(app, line);
    }
}

pub fn emit_tool_log_opt(app: Option<&AppHost>, line: impl Into<String>) {
    if let Some(app) = app {
        app.emit(AppEvent::ToolLog(LogEvent { line: line.into() }));
    }
}

pub fn emit_progress(app: &AppHost, step: &str, percent: u32) {
    app.emit(AppEvent::Progress(ProgressEvent {
        step: step.to_string(),
        percent,
        operation_id: progress_owner(),
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn work_in_its_own_task_reports_for_whoever_asked() {
        let work = async { spawn_reporting(async { progress_owner() }).await.unwrap() };
        let owner = PROGRESS_OPERATION_ID.scope(Some("mine".into()), work).await;
        assert_eq!(owner.as_deref(), Some("mine"));
        assert_eq!(
            spawn_reporting(async { progress_owner() }).await.unwrap(),
            None
        );
    }
}
