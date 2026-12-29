//! Owns the Tokio runtime and the application. Backend work always runs on Tokio; the window only
//! awaits the result.

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;

use ro_launcher_app::Application;
use ro_launcher_app::api;
use ro_launcher_app::host::{AppEvent, AppHost, HostAdapter};
use ro_launcher_app::models::update::UpdateUnavailableReason;
use tokio::runtime::Runtime;

use crate::inbox::{Inbox, Outbox, pair};
use crate::saves::{Saves, Unsaved};

#[derive(Clone)]
pub struct Backend {
    pub host: AppHost,
    app: Arc<Application>,
    saves: Arc<Saves>,
    runtime: Arc<Runtime>,
}

/// The tools that act on the running game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Autopot,
    Autobuff,
    Spammer,
}

/// A tool that kept its previous settings, and why.
pub type ToolFailure = (Tool, String);

fn failure(tool: Tool, result: Result<(), String>) -> Option<ToolFailure> {
    result.err().map(|error| (tool, error))
}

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
        let task = self
            .runtime
            .spawn(operation(self.app.clone(), self.host.clone()));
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
        let task = self.runtime.spawn_blocking(move || operation(&app));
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
    ) -> impl Future<Output = Result<Vec<ToolFailure>, String>> + use<> {
        self.saves.post(unsaved);
        let saves = self.saves.clone();
        self.run(|app, host| async move {
            let Some((_turn, unsaved)) = saves.next().await else {
                // An earlier save already took these edits with it.
                return Ok(Vec::new());
            };
            api::save_servers(&app, unsaved.servers)?;
            let mut failures = Vec::new();
            if let Some(config) = unsaved.autopot {
                failures.extend(failure(
                    Tool::Autopot,
                    api::update_autopot_config(&app, config),
                ));
            }
            if let Some(config) = unsaved.autobuff {
                let result = api::update_autobuff_config(&app, config);
                failures.extend(failure(Tool::Autobuff, result));
            }
            if let Some(config) = unsaved.spammer {
                let result = api::update_spammer_config(host, &app, config).await;
                failures.extend(failure(Tool::Spammer, result));
            }
            Ok(failures)
        })
    }

    /// Writes what is still unsaved, then stops everything.
    pub fn shutdown(&self) {
        self.runtime.block_on(async {
            if let Some((_turn, unsaved)) = self.saves.next().await
                && let Err(error) = api::save_servers(&self.app, unsaved.servers)
            {
                eprintln!("[ro-launcher] last changes not saved: {error}");
            }
            self.app.shutdown().await;
        });
    }
}
