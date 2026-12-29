//! Owns the Tokio runtime and the application. Backend work always runs on Tokio; the window only
//! awaits the result.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use ro_launcher_app::Application;
use ro_launcher_app::api;
use ro_launcher_app::host::{AppEvent, AppHost, HostAdapter};
use ro_launcher_app::models::update::UpdateUnavailableReason;
use ro_launcher_app::updater::{RelaunchAdmission, ReleaseChannel};
use tokio::runtime::Runtime;
use tokio_util::task::TaskTracker;

use crate::inbox::{Inbox, Outbox, pair};
use crate::package::Package;
use crate::saves::{Delivered, Saves, Unsaved};

#[derive(Clone)]
pub struct Backend {
    pub host: AppHost,
    app: Arc<Application>,
    saves: Arc<Saves>,
    /// Everything the window asked for that has not finished.
    operations: TaskTracker,
    /// The ones among them that are changing an environment.
    building: TaskTracker,
    scans: Arc<tokio::sync::Mutex<()>>,
    package: Option<Arc<Package>>,
    relaunch: Arc<OnceLock<(PathBuf, RelaunchAdmission)>>,
    runtime: Arc<Runtime>,
}

/// How long closing waits for an operation to finish or undo itself. Whatever is left after that is
/// recovered the next time the environment is used.
const SETTLES: Duration = Duration::from_secs(5);
const BUILD_SETTLES: Duration = Duration::from_secs(30);

struct Adapter {
    outbox: Outbox,
    package: Option<Arc<Package>>,
}

impl HostAdapter for Adapter {
    fn emit(&self, event: AppEvent) {
        self.outbox.post(event);
    }

    fn resource_dirs(&self) -> Vec<PathBuf> {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join("resources")));
        // A development build has no resources next to it.
        let source = cfg!(debug_assertions)
            .then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources"));
        installed.into_iter().chain(source).collect()
    }

    fn packaged_appimage(&self) -> Result<PathBuf, UpdateUnavailableReason> {
        self.package
            .as_ref()
            .ok_or(UpdateUnavailableReason::NotPackaged)?
            .replaceable()
    }
}

impl Backend {
    pub fn start() -> (Self, Inbox) {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("no se pudo iniciar el runtime");
        let (outbox, inbox) = pair();
        let package = Package::current().map(Arc::new);
        let adapter = Adapter {
            outbox,
            package: package.clone(),
        };
        let backend = Self {
            host: AppHost::new(adapter, runtime.handle().clone()),
            app: Arc::new(Application::new(env!("CARGO_PKG_VERSION"))),
            saves: Arc::default(),
            operations: TaskTracker::new(),
            building: TaskTracker::new(),
            scans: Arc::default(),
            package,
            relaunch: Arc::default(),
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

    /// For operations that change an environment. Closing waits longer for them: one repaired in
    /// place has to be put back in order by the same programs that closing would stop.
    pub fn build<T, F, O>(
        &self,
        operation: O,
    ) -> impl Future<Output = Result<T, String>> + use<T, F, O>
    where
        O: FnOnce(Arc<Application>, AppHost) -> F,
        T: Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        let building = self.building.token();
        self.run(|app, host| {
            let work = operation(app, host);
            async move {
                let _building = building;
                work.await
            }
        })
    }

    /// Memory searches take turns. One that was cancelled leaves nothing behind for the next, even
    /// if it had not started when it was cancelled.
    pub fn scan<T, F, O>(
        &self,
        cancelled: Arc<AtomicBool>,
        operation: O,
    ) -> impl Future<Output = Result<T, String>> + use<T, F, O>
    where
        O: FnOnce(Arc<Application>, AppHost) -> F + Send + 'static,
        T: Send + 'static,
        F: Future<Output = Result<T, String>> + Send + 'static,
    {
        let turns = self.scans.clone();
        self.run(|app, host| async move {
            let _turn = turns.lock().await;
            let gone = || cancelled.load(Ordering::Acquire);
            if gone() {
                return Err("Búsqueda cancelada".into());
            }
            let result = operation(app.clone(), host).await;
            if gone() {
                api::cancel_autopot_memory_scan(&app);
            }
            result
        })
    }

    /// Writes the edits and then hands the changed settings to the tools that are running. A burst
    /// of edits collapses into the last one.
    pub fn save(
        &self,
        unsaved: Unsaved,
    ) -> impl Future<Output = Result<Option<Delivered>, String>> + use<> {
        self.saves.post(unsaved);
        let saves = self.saves.clone();
        self.run(|app, host| async move {
            saves
                .write(
                    |servers| api::change_servers(&app, servers),
                    |tools| api::update_running_tools(host, &app, tools),
                )
                .await
        })
    }

    pub fn release_channel(&self) -> Result<Arc<ReleaseChannel>, String> {
        ReleaseChannel::new(self.host.clone(), env!("CARGO_PKG_VERSION")).map(Arc::new)
    }

    /// Keeps new games out from now on, and opens the installed version once this one is done.
    pub fn relaunch_after_shutdown(&self, admission: RelaunchAdmission) -> Result<(), String> {
        let package = self.package.as_ref();
        let target = package
            .ok_or("Esta ventana no viene de un AppImage instalado")?
            .next()?;
        self.relaunch
            .set((target, admission))
            .map_err(|_| "Ya se está reiniciando".into())
    }

    /// The version to open now that everything stopped, if the player asked for it.
    pub fn next_version(&self) -> Option<&Path> {
        self.relaunch.get().map(|(target, _)| target.as_path())
    }

    /// Takes effect before returning.
    pub fn cancel_memory_scan(&self) {
        api::cancel_autopot_memory_scan(&self.app);
    }

    /// Writes what is still unsaved, lets a change to an environment finish, stops everything, and
    /// gives the other operations a moment to notice.
    pub fn shutdown(&self) {
        self.runtime.block_on(async {
            // The tools are about to stop: only the disk matters now.
            let last = self.saves.write(
                |servers| api::change_servers(&self.app, servers),
                async |_| Vec::new(),
            );
            if let Err(error) = last.await {
                eprintln!("[ro-launcher] last changes not saved: {error}");
            }
            settle(&self.building, BUILD_SETTLES, "environment change").await;
            self.app.shutdown().await;
            settle(&self.operations, SETTLES, "operation").await;
        });
    }
}

async fn settle(tasks: &TaskTracker, limit: Duration, what: &str) {
    tasks.close();
    if tokio::time::timeout(limit, tasks.wait()).await.is_err() {
        eprintln!(
            "[ro-launcher] closing with {} {what}(s) unfinished after {limit:?}",
            tasks.len()
        );
    }
}
