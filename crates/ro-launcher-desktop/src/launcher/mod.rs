//! What the window shows and the actions behind its buttons. No drawing here.
//!
//! This file holds the state, the server list and the environment check. The rest of the actions
//! are in `play`, `settings` and `combat`.

mod combat;
mod play;
mod settings;

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::*;
use ro_launcher_app::api::{self, PlayTarget};
use ro_launcher_app::host::ExitEvent;
use ro_launcher_app::models::dependency::DependencyStatus;
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::runner::RunnerInfo;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::settings::AppSettings;

use crate::backend::Backend;
use crate::inbox::{Inbox, MAX_LOG_LINES, Mail};
use crate::saves::Unsaved;
use combat::Combat;
pub use play::Rebuild;

/// A tool says it is off slightly before the backend lets go of it.
const TOOL_SETTLES: Duration = Duration::from_millis(200);
const BUSY: &str = "Espera a que termine la operación en curso";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Loading,
    Saving,
    /// Checking or building the environment.
    Preparing,
    /// Bringing in a runner from a local package.
    Importing,
    Launching,
}

/// Answer of the environment check for the current selection.
pub enum Environment {
    Unknown,
    Checking,
    Known(Box<DependencyStatus>),
    Failed(String),
}

pub struct Launcher {
    pub backend: Backend,
    pub servers: Vec<ServerConfig>,
    pub selected: Option<String>,
    pub settings: Option<AppSettings>,
    pub runners: Vec<RunnerInfo>,
    pub clients: Vec<GameClientSnapshot>,
    pub environment: Environment,
    pub activity: Activity,
    pub progress: Option<ProgressEvent>,
    pub error: Option<String>,
    pub logs: VecDeque<String>,
    /// How many lines were ever logged, so the window can tell when there are new ones.
    pub logged: usize,
    /// Runs of the game recorded on this computer.
    pub observations: usize,
    pub combat: Combat,
    operation: String,
    /// Cleared when the selection changes, so a pending preparation does not start building.
    wanted: Arc<AtomicBool>,
    /// Latest requests; an older answer arriving late is ignored.
    check: u64,
    census: u64,
    /// Another look at the running tools is already on its way.
    rechecking: bool,
}

/// Closing the window gives up on whatever was still being prepared.
impl Drop for Launcher {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Release);
    }
}

impl Launcher {
    pub fn new(backend: Backend, inbox: Inbox, cx: &mut Context<Self>) -> Self {
        let mut launcher = Self {
            backend,
            servers: Vec::new(),
            selected: None,
            settings: None,
            runners: Vec::new(),
            clients: Vec::new(),
            environment: Environment::Unknown,
            activity: Activity::Loading,
            progress: None,
            error: None,
            logs: VecDeque::new(),
            logged: 0,
            observations: 0,
            combat: Combat::new(),
            operation: String::new(),
            wanted: Arc::new(AtomicBool::new(true)),
            check: 0,
            census: 0,
            rechecking: false,
        };
        launcher.listen(inbox, cx);
        launcher.load(cx);
        launcher
    }

    fn listen(&self, mut inbox: Inbox, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Some(mail) = inbox.next().await {
                if this.update(cx, |this, cx| this.receive(mail, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn receive(&mut self, mail: Mail, cx: &mut Context<Self>) {
        for line in mail.logs {
            self.log(line);
        }
        if let Some(progress) = mail.progress {
            let ours = progress.operation_id.as_deref() == Some(self.operation.as_str());
            if ours && self.activity == Activity::Preparing {
                self.progress = Some(progress);
            }
        }
        if self
            .combat
            .receive(mail.autopot, mail.autobuff, mail.spammer)
        {
            self.recheck_tools(cx);
        }
        for exit in mail.exits {
            self.report_exit(exit);
        }
        if mail.clients_changed {
            self.refresh_clients(cx);
        }
        cx.notify();
    }

    fn recheck_tools(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.rechecking, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOOL_SETTLES).await;
            this.update(cx, |this, cx| {
                this.rechecking = false;
                this.refresh_clients(cx);
            })
        })
        .detach();
    }

    fn report_exit(&mut self, exit: ExitEvent) {
        if exit.requested || exit.code == 0 {
            self.log(format!("{} cerrado", exit.server_name));
        } else {
            let message = format!("{} terminó con código {}", exit.server_name, exit.code);
            self.log(message.clone());
            self.error = Some(message);
        }
    }

    pub fn log(&mut self, line: String) {
        if self.logs.len() == MAX_LOG_LINES {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
        self.logged += 1;
    }

    /// The backend list is the truth; events only say when to ask again.
    fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        self.census += 1;
        let census = self.census;
        let request = self.backend.run(|app, _| async move {
            let clients = api::list_game_clients(&app)?;
            Ok((clients, api::running_tools(&app).await))
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if census != this.census {
                    return;
                }
                match result {
                    Ok((clients, running)) => {
                        this.combat.follow(&clients, &running);
                        this.clients = clients;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.activity = Activity::Loading;
        self.error = None;
        let request = self.backend.run(|app, _| async move {
            let settings = api::load_settings(&app).await?;
            let runners = api::list_runners().await?;
            let servers = api::list_servers(&app)?;
            Ok((servers, settings, runners, api::take_storage_notices(&app)?))
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                match result {
                    Ok((servers, settings, runners, notices)) => {
                        for notice in notices {
                            this.log(notice.message);
                        }
                        this.selected = servers.first().map(|server| server.id.clone());
                        this.servers = servers;
                        this.settings = Some(settings);
                        this.runners = runners;
                        this.check_environment(cx);
                        this.count_observations(cx);
                    }
                    Err(error) => {
                        this.error = Some(format!("No se pudieron cargar tus datos: {error}"));
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Until the list was read, the empty one shown here must never be written over it.
    pub fn loaded(&self) -> bool {
        self.settings.is_some()
    }

    pub fn is_playing(&self, server: &str) -> bool {
        self.clients.iter().any(|client| client.server_id == server)
    }

    pub fn busy(&self) -> bool {
        self.activity != Activity::Idle
    }

    pub fn selected_server(&self) -> Option<&ServerConfig> {
        let id = self.selected.as_ref()?;
        self.servers.iter().find(|server| &server.id == id)
    }

    fn target(&self) -> Option<PlayTarget> {
        Some(PlayTarget {
            server: self.selected_server()?.clone(),
            default_runner: self.settings.as_ref()?.default_runner.clone(),
        })
    }

    pub fn select(&mut self, id: String, cx: &mut Context<Self>) {
        // Once the game is starting there is no way back, so its server stays in view.
        if self.selected.as_ref() == Some(&id) || self.activity == Activity::Launching {
            return;
        }
        self.wanted.store(false, Ordering::Release);
        self.selected = Some(id);
        self.error = None;
        self.check_environment(cx);
        cx.notify();
    }

    pub fn check_environment(&mut self, cx: &mut Context<Self>) {
        self.check += 1;
        let check = self.check;
        let Some(target) = self.target() else {
            self.environment = Environment::Unknown;
            return;
        };
        self.environment = Environment::Checking;
        let request = self.backend.run(|_, host| async move {
            api::check_dependencies(host, Some(target.server), Some(target.default_runner)).await
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if check == this.check {
                    this.environment = match result {
                        Ok(status) => Environment::Known(Box::new(status)),
                        Err(error) => Environment::Failed(error),
                    };
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// Adds a server, or changes the one with `id`. The caller keeps its form open on an error.
    pub fn put_server(
        &mut self,
        id: Option<&str>,
        edit: impl FnOnce(&mut ServerConfig),
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.busy() {
            return Err(BUSY.into());
        }
        if !self.loaded() {
            return Err("La lista de servidores no se pudo cargar. Vuelve a intentarlo".into());
        }
        let mut servers = self.servers.clone();
        let index = match id {
            None => {
                servers.push(ServerConfig::new("", ""));
                servers.len() - 1
            }
            Some(id) => servers
                .iter()
                .position(|server| server.id == id)
                .ok_or("Ese servidor ya no está en la lista")?,
        };
        let server = &mut servers[index];
        edit(server);
        server.validate_executable_available()?;
        let id = server.id.clone();
        self.save_servers(servers, Some(id), cx);
        Ok(())
    }

    /// Takes in a server the backend just wrote on its own, and writes the list again: a save that
    /// was already waiting did not know about it.
    pub fn adopt(&mut self, server: ServerConfig, cx: &mut Context<Self>) {
        if !self.loaded() {
            self.load(cx);
            return;
        }
        let id = server.id.clone();
        self.servers.retain(|known| known.id != id);
        self.servers.push(server);
        self.write(Unsaved::servers(self.servers.clone()), cx);
        self.select(id, cx);
    }

    /// Saves without holding the window up.
    fn write(&mut self, unsaved: Unsaved, cx: &mut Context<Self>) {
        let reaches_tools = unsaved.changes.is_some();
        let request = self.backend.save(unsaved);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(failures) => this.combat.keep_failures(failures),
                    Err(error) => this.error = Some(format!("No se pudo guardar: {error}")),
                }
                if reaches_tools {
                    this.refresh_clients(cx);
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Only forgets the entry. The game and its environment stay on disk. A server being played
    /// stays: its tools could not be reached without it.
    pub fn remove_server(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.loaded() || self.is_playing(id) {
            return;
        }
        let mut servers = self.servers.clone();
        servers.retain(|server| server.id != id);
        let selected = self
            .selected
            .clone()
            .filter(|selected| selected != id)
            .or_else(|| servers.first().map(|server| server.id.clone()));
        self.save_servers(servers, selected, cx);
    }

    /// Adding or removing keeps the window busy until it is on disk, because playing needs it.
    fn save_servers(
        &mut self,
        servers: Vec<ServerConfig>,
        selected: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        self.activity = Activity::Saving;
        self.error = None;
        self.servers = servers;
        self.selected = selected;
        let request = self.backend.save(Unsaved::servers(self.servers.clone()));
        self.finish_save(async { request.await.map(|_| ()) }, |_| {}, cx);
    }

    fn finish_save(
        &mut self,
        request: impl Future<Output = Result<(), String>> + 'static,
        apply: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                match result {
                    Ok(()) => {
                        apply(this);
                        this.check_environment(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
    }
}
