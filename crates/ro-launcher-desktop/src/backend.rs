//! Owns the Tokio runtime and the application. Backend work always runs on Tokio; the window only
//! awaits the result.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ro_launcher_app::Application;
use ro_launcher_app::api::{self, CombatTool};
use ro_launcher_app::host::{AppEvent, AppHost, HostAdapter};
use ro_launcher_app::models::update::UpdateUnavailableReason;
use tokio::runtime::Runtime;
use tokio_util::task::TaskTracker;

use crate::inbox::{Inbox, Outbox, pair};
use crate::saves::{Saves, Unsaved};

#[derive(Clone)]
pub struct Backend {
    pub host: AppHost,
    app: Arc<Application>,
    saves: Arc<Saves>,
    /// Everything the window asked for that has not finished.
    operations: TaskTracker,
    runtime: Arc<Runtime>,
}

/// How long closing waits for an operation to finish or undo itself. Whatever is left after that is
/// recovered the next time the environment is used.
const SETTLE: Duration = Duration::from_secs(5);

struct Adapter(Outbox);

impl HostAdapter for Adapter {
    fn emit(&self, event: AppEvent) {
        self.0.post(event);
    }

    fn resource_dirs(&self) -> Vec<PathBuf> {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("resources")));
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources");
        installed.into_iter().chain([source]).collect()
    }

    fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        // There is no signed package for this window yet.
        Err(UpdateUnavailableReason::NotPackaged)
    }
}

impl Backend {
    pub fn start() -> (Self, Inbox) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("no se pudo iniciar el runtime");
        let (outbox, inbox) = pair();
        let backend = Self {
            host: AppHost::new(Adapter(outbox), runtime.handle().clone()),
            app: Arc::new(Application::new(env!("CARGO_PKG_VERSION"))),
            saves: Arc::default(),
            operations: TaskTracker::new(),
            runtime: Arc::new(runtime),
        };
        (backend, inbox)
    }

    /// Runs an operation to the end, even if the window stops waiting for it.
    pub fn run<T, F, O>(
        &self,
        operation: O,
    ) -> impl Future<Output = Result<T, String>> + use<T, F, O>
    where
        O: FnOnce(Arc<Application>, AppHost) -> F,
        T: Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        let work = operation(self.app.clone(), self.host.clone());
        let task = self.runtime.spawn(self.operations.track_future(work));
        async move {
            task.await
                .unwrap_or_else(|error| Err(format!("La operación se interrumpió: {error}")))
        }
    }

    /// Same, for operations that read or write files without yielding.
    pub fn run_blocking<T, O>(
        &self,
        operation: O,
    ) -> impl Future<Output = Result<T, String>> + use<T, O>
    where
        T: Send + 'static,
        O: FnOnce(&Application) -> Result<T, String> + Send + 'static,
    {
        let app = self.app.clone();
        let running = self.operations.token();
        let task = self.runtime.spawn_blocking(move || {
            let _running = running;
            operation(&app)
        });
        async move {
            task.await
                .unwrap_or_else(|error| Err(format!("La operación se interrumpió: {error}")))
        }
    }

    /// Writes the server list and then hands the changed settings to the tools that are running.
    /// Saves happen one by one and in order; a burst of edits collapses into the last one.
    pub fn save(
        &self,
        unsaved: Unsaved,
    ) -> impl Future<Output = Result<Vec<(CombatTool, String)>, String>> + use<> {
        self.saves.post(unsaved);
        let saves = self.saves.clone();
        self.run(|app, host| async move {
            let written = saves
                .write(|servers| api::save_servers(&app, servers))
                .await?;
            Ok(match written {
                Some(changes) => api::update_running_tools(host, &app, changes).await,
                None => Vec::new(),
            })
        })
    }

    /// Takes effect before returning, so it can never cancel the search that comes next.
    pub fn cancel_memory_scan(&self) {
        api::cancel_autopot_memory_scan(&self.app);
    }

    /// Writes what is still unsaved, stops everything, and gives running operations a moment to
    /// finish or undo what they were doing.
    pub fn shutdown(&self) {
        self.runtime.block_on(async {
            let last = self
                .saves
                .write(|servers| api::save_servers(&self.app, servers));
            if let Err(error) = last.await {
                eprintln!("[ro-launcher] last changes not saved: {error}");
            }
            self.app.shutdown().await;
            self.operations.close();
            let _ = tokio::time::timeout(SETTLE, self.operations.wait()).await;
        });
    }
}
