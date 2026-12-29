use crate::host::{AppEvent, AppHost, LogEvent};
use crate::models::progress::ProgressEvent;

tokio::task_local! {
    pub(crate) static PROGRESS_OPERATION_ID: Option<String>;
}

pub fn emit_log(app: &AppHost, line: impl Into<String>) -> Result<(), String> {
    app.emit(AppEvent::Log(LogEvent { line: line.into() }))
}

pub fn emit_log_opt(app: Option<&AppHost>, line: impl Into<String>) {
    if let Some(app) = app {
        let _ = emit_log(app, line);
    }
}

pub fn emit_tool_log_opt(app: Option<&AppHost>, line: impl Into<String>) {
    if let Some(app) = app {
        let _ = app.emit(AppEvent::ToolLog(LogEvent { line: line.into() }));
    }
}

pub fn emit_progress(app: &AppHost, step: &str, percent: u32) -> Result<(), String> {
    app.emit(AppEvent::Progress(ProgressEvent {
        step: step.to_string(),
        percent,
        operation_id: PROGRESS_OPERATION_ID.try_with(Clone::clone).ok().flatten(),
    }))
}
