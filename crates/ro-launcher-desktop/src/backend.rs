//! Owns the Tokio runtime and the application. Backend work always runs on Tokio; the window only
//! awaits the result.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use futures::FutureExt;
use futures::future::LocalBoxFuture;
use ro_launcher_app::Application;
use ro_launcher_app::api::{self, CombatTool, DiskMeter, PlayTarget, Preparation};
use ro_launcher_app::host::{AppEvent, AppHost, HostAdapter};
use ro_launcher_app::models::dependency::{DependencyStatus, InputAccess};
use ro_launcher_app::models::disk::{DiskSize, StoredEnvironment};
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::launch::LaunchValues;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::ServerToolsStatus;
use ro_launcher_app::models::update::UpdateUnavailableReason;
use ro_launcher_app::updater::{RelaunchAdmission, ReleaseChannel};
use tokio::runtime::Runtime;
use tokio_util::task::TaskTracker;

use crate::inbox::{Inbox, Outbox, pair};
use crate::package::Package;
use crate::saves::{Delivered, Saves, Unsaved};
#[cfg(test)]
use crate::script::Script;

/// What a request returns when a window test may have to answer it.
pub type Answer<T> = LocalBoxFuture<'static, Result<T, String>>;

/// Every open game and every combat tool that is on.
pub type Census = (Vec<GameClientSnapshot>, Vec<CombatTool>);
/// The game that was opened, and everything that is open and running right after.
pub type Launched = (Result<GameClientSnapshot, String>, Result<Census, String>);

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
    /// Set in window tests: nothing runs, the test answers.
    #[cfg(test)]
    script: Option<Arc<Script>>,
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
            .then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../resources"));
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
            #[cfg(test)]
            script: None,
        };
        (backend, inbox)
    }

    /// Its operations never run. What the script does not know how to answer makes the test fail.
    #[cfg(test)]
    pub fn scripted() -> (Self, Arc<Script>) {
        let script = Arc::new(Script::default());
        let backend = Self {
            script: Some(script.clone()),
            ..Self::start().0
        };
        (backend, script)
    }

    /// Looks at what the system lets the combat tools do.
    pub fn check_input(&self) -> Answer<InputAccess> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.input.ask("input");
        }
        self.run_blocking(|_| Ok(api::check_input_access()))
            .boxed_local()
    }

    /// Looks at everything a server needs to run.
    pub fn check_server(&self, server: ServerConfig, runner: String) -> Answer<DependencyStatus> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.checks.ask(&server.id);
        }
        self.run(|_, host| async move {
            api::check_dependencies(host, Some(server), Some(runner)).await
        })
        .boxed_local()
    }

    /// Looks for what came with a client: its setup program, its patcher and dgVoodoo.
    pub fn find_tools(&self, server: ServerConfig) -> Answer<ServerToolsStatus> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.tools.ask(&server.id);
        }
        self.run(|_, host| async move { api::scan_server_tools(host, server).await })
            .boxed_local()
    }

    /// Every environment on this disk, before knowing how much each one takes.
    pub fn environments(&self, default_runner: String) -> Answer<Vec<StoredEnvironment>> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.environments.ask(&default_runner);
        }
        self.run_blocking(move |app| api::list_environments(app, &default_runner))
            .boxed_local()
    }

    /// Adds up what an environment takes. `None` once `cancelled` is set.
    pub fn measure(
        &self,
        path: String,
        meter: Arc<Mutex<DiskMeter>>,
        cancelled: Arc<AtomicBool>,
    ) -> Answer<Option<DiskSize>> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.sizes.ask(&path);
        }
        self.run_blocking(move |_| {
            let mut meter = meter.lock().map_err(|_| "La medición se interrumpió")?;
            Ok(meter.measure(Path::new(&path), || cancelled.load(Ordering::Acquire)))
        })
        .boxed_local()
    }

    /// Leaves a server ready to play. It does not start building once `wanted` is cleared.
    pub fn prepare(
        &self,
        target: PlayTarget,
        operation: String,
        wanted: Arc<AtomicBool>,
    ) -> Answer<Preparation> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.preparations.ask(&target.server.id);
        }
        self.build(|app, host| async move {
            let wanted = || wanted.load(Ordering::Acquire);
            api::prepare_play(host, &app, &target, operation, wanted).await
        })
        .boxed_local()
    }

    pub fn census(&self) -> Answer<Census> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.censuses.ask("clients");
        }
        self.run(|app, _| async move { api::playing_now(&app).await })
            .boxed_local()
    }

    /// Starts the game of a server that is ready.
    pub fn launch(
        &self,
        target: PlayTarget,
        client: String,
        values: LaunchValues,
    ) -> Answer<Launched> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            let arguments = target.server.launch.render_args(&values).unwrap();
            let asked = [vec![target.server.id], arguments].concat();
            return script.launches.ask(&asked.join(" "));
        }
        self.run(|app, host| async move {
            let result = api::launch_prepared(host, &app, &target, client, values).await;
            Ok((result, api::playing_now(&app).await))
        })
        .boxed_local()
    }

    fn assert_live(&self) {
        #[cfg(test)]
        assert!(
            self.script.is_none(),
            "the window asked for something this test does not answer"
        );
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
        self.assert_live();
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
        self.assert_live();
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
    pub fn save(&self, unsaved: Unsaved) -> Answer<Option<Delivered>> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            let server = &unsaved.servers.put[0];
            let asked = format!("{} HP {}", server.id, server.autopot.hp_percent);
            return script.saves.ask(&asked);
        }
        self.saves.post(unsaved);
        self.write_waiting().boxed_local()
    }

    /// Tries again to write what an earlier save could not.
    pub fn save_again(&self) -> Answer<Option<Delivered>> {
        #[cfg(test)]
        if let Some(script) = &self.script {
            return script.saves.ask("again");
        }
        self.write_waiting().boxed_local()
    }

    /// Whether some change is still waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.saves.pending()
    }

    fn write_waiting(&self) -> impl Future<Output = Result<Option<Delivered>, String>> + use<> {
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
