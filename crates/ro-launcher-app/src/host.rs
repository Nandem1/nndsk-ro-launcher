//! The only surface the backend needs from whatever draws the window.

use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use tokio::runtime::Handle;

use crate::models::{
    autobuff::AutobuffStatusEvent,
    autopot::AutopotStatusEvent,
    game_client::GameClientSnapshot,
    progress::ProgressEvent,
    spammer::SpammerStatusEvent,
    update::{UpdateSnapshot, UpdateUnavailableReason},
};

#[derive(Debug, Clone, Serialize)]
pub struct LogEvent {
    pub line: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExitEvent {
    pub client_id: String,
    pub server_id: String,
    pub server_name: String,
    pub code: i32,
    pub requested: bool,
}

/// Everything the backend tells the UI without being asked.
#[derive(Debug, Clone)]
pub enum AppEvent {
    Log(LogEvent),
    ToolLog(LogEvent),
    Progress(ProgressEvent),
    GameExit(ExitEvent),
    GameClient(GameClientSnapshot),
    AutopotStatus(AutopotStatusEvent),
    AutobuffStatus(AutobuffStatusEvent),
    SpammerStatus(SpammerStatusEvent),
    Update(UpdateSnapshot),
}

pub trait HostAdapter: Send + Sync + 'static {
    /// Best effort and non-blocking: queue the event or drop it. A UI that is slow or gone must
    /// never change the outcome of an operation, which is why this returns nothing.
    fn emit(&self, event: AppEvent);
    /// Directories that may hold bundled resources, in order of preference.
    fn resource_dirs(&self) -> Vec<PathBuf>;
    /// The AppImage this process runs from, when it is one the updater may replace.
    fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason>;
}

/// Cheap clonable handle that background tasks keep for as long as they need it.
#[derive(Clone)]
pub struct AppHost {
    adapter: Arc<dyn HostAdapter>,
    runtime: Handle,
}

impl AppHost {
    pub fn new(adapter: impl HostAdapter, runtime: Handle) -> Self {
        Self {
            adapter: Arc::new(adapter),
            runtime,
        }
    }

    pub(crate) fn emit(&self, event: AppEvent) {
        self.adapter.emit(event);
    }

    pub(crate) fn resource_dirs(&self) -> Vec<PathBuf> {
        self.adapter.resource_dirs()
    }

    pub(crate) fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        self.adapter.packaged_appimage()
    }

    /// The host's runtime. Synchronous operations may arrive on a UI thread, where
    /// `tokio::spawn` has no ambient runtime and would panic.
    pub(crate) fn runtime(&self) -> &Handle {
        &self.runtime
    }
}
