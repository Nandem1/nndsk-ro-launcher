//! What the window shows and the actions behind its buttons. No drawing here.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui_kit::*;
use ro_launcher_app::api::{self, PlayTarget, Preparation};
use ro_launcher_app::host::ExitEvent;
use ro_launcher_app::models::dependency::DependencyStatus;
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::launch::{LaunchValues, extract_launch_fields};
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::runner::RunnerInfo;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::settings::AppSettings;

use crate::backend::Backend;
use crate::inbox::{Inbox, MAX_LOG_LINES, Mail};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Idle,
    Loading,
    Saving,
    /// Checking or building the environment.
    Preparing,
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
    backend: Backend,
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
    operation: String,
    /// Cleared when the selection changes, so a pending preparation does not start building.
    wanted: Arc<AtomicBool>,
    /// Latest requests; an older answer arriving late is ignored.
    check: u64,
    census: u64,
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
            operation: String::new(),
            wanted: Arc::new(AtomicBool::new(true)),
            check: 0,
            census: 0,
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
        for exit in mail.exits {
            self.report_exit(exit);
        }
        if mail.clients_changed {
            self.refresh_clients(cx);
        }
        cx.notify();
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
    }

    /// The backend list is the truth; events only say when to ask again.
    fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        self.census += 1;
        let census = self.census;
        let request = self.backend.run_blocking(api::list_game_clients);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if census != this.census {
                    return;
                }
                match result {
                    Ok(clients) => this.clients = clients,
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
            Ok((api::list_servers(&app)?, settings, runners))
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                match result {
                    Ok((servers, settings, runners)) => {
                        this.selected = servers.first().map(|server| server.id.clone());
                        this.servers = servers;
                        this.settings = Some(settings);
                        this.runners = runners;
                        this.check_environment(cx);
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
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
        if self.selected.as_ref() == Some(&id) {
            return;
        }
        self.wanted.store(false, Ordering::Release);
        self.selected = Some(id);
        self.error = None;
        self.check_environment(cx);
        cx.notify();
    }

    fn check_environment(&mut self, cx: &mut Context<Self>) {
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

    pub fn add_server(&mut self, name: &str, executable: &str, cx: &mut Context<Self>) -> bool {
        let server = ServerConfig::new(name.trim(), executable.trim());
        if let Err(error) = server
            .validate()
            .and_then(|()| server.validate_executable_available())
        {
            self.error = Some(error);
            cx.notify();
            return false;
        }
        let id = server.id.clone();
        let mut servers = self.servers.clone();
        servers.push(server);
        self.save_servers(servers, Some(id), cx);
        true
    }

    /// Only forgets the entry. The game and its environment stay on disk.
    pub fn remove_server(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut servers = self.servers.clone();
        servers.retain(|server| server.id != id);
        let selected = self
            .selected
            .clone()
            .filter(|selected| selected != id)
            .or_else(|| servers.first().map(|server| server.id.clone()));
        self.save_servers(servers, selected, cx);
    }

    fn save_servers(
        &mut self,
        servers: Vec<ServerConfig>,
        selected: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let saved = servers.clone();
        self.save(
            move |app| api::save_servers(app, saved),
            move |this| {
                this.servers = servers;
                this.selected = selected;
            },
            cx,
        );
    }

    pub fn set_runner(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(mut settings) = self.settings.clone() else {
            return;
        };
        if settings.default_runner == path {
            return;
        }
        settings.default_runner = path;
        if self.busy() {
            return;
        }
        self.activity = Activity::Saving;
        self.error = None;
        let saved = settings.clone();
        let request = self
            .backend
            .run(|app, _| async move { api::save_settings(&app, saved).await });
        self.finish_save(request, move |this| this.settings = Some(settings), cx);
    }

    fn save(
        &mut self,
        write: impl FnOnce(&ro_launcher_app::Application) -> Result<(), String> + Send + 'static,
        apply: impl FnOnce(&mut Self) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        self.activity = Activity::Saving;
        self.error = None;
        let request = self.backend.run_blocking(write);
        self.finish_save(request, apply, cx);
    }

    /// One save at a time, and the window changes only after the disk did: there is nothing to
    /// reorder or roll back.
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

    /// Values the launch arguments ask for, such as a user name.
    pub fn required_fields(&self) -> Vec<String> {
        self.selected_server()
            .and_then(|server| extract_launch_fields(server.launch.active_args()).ok())
            .unwrap_or_default()
    }

    /// Prepares the environment and, only when nothing had to be built, starts the game.
    pub fn play(&mut self, values: LaunchValues, cx: &mut Context<Self>) {
        let Some(target) = self.target().filter(|_| !self.busy()) else {
            return;
        };
        self.activity = Activity::Preparing;
        self.progress = None;
        self.error = None;
        self.operation = uuid::Uuid::new_v4().to_string();
        self.wanted = Arc::new(AtomicBool::new(true));
        let (wanted, operation) = (self.wanted.clone(), self.operation.clone());
        let preparing = target.clone();
        let request = self.backend.run(|app, host| async move {
            let still_wanted = || wanted.load(Ordering::Acquire);
            api::prepare_play(host, &app, &preparing, operation, still_wanted).await
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.progress = None;
                this.activity = Activity::Idle;
                match result {
                    // Moving to another server cancels the launch, not just the drawing of it.
                    Ok(Preparation::Ready) if this.wanted.load(Ordering::Acquire) => {
                        this.launch(target, values, cx);
                    }
                    Ok(_) => this.check_environment(cx),
                    Err(error) => {
                        // It belongs to the server that was left; do not blame the new one.
                        if this.wanted.load(Ordering::Acquire) {
                            this.error = Some(error);
                        } else {
                            this.log(format!("{}: {error}", target.server.name));
                        }
                        this.check_environment(cx);
                    }
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn launch(&mut self, target: PlayTarget, values: LaunchValues, cx: &mut Context<Self>) {
        self.activity = Activity::Launching;
        self.log(format!("Lanzando {}...", target.server.name));
        let client_id = uuid::Uuid::new_v4().to_string();
        let request = self.backend.run(|app, host| async move {
            api::launch_prepared(host, &app, &target, client_id, values).await
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                if let Err(error) = result {
                    this.log(error.clone());
                    this.error = Some(error);
                }
                this.refresh_clients(cx);
                cx.notify();
            })
        })
        .detach();
    }

    pub fn stop(&mut self, client_id: String, cx: &mut Context<Self>) {
        let request = self
            .backend
            .run(|app, _| async move { api::stop_game(&app, client_id).await });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if let Err(error) = result {
                    this.error = Some(error);
                }
                this.refresh_clients(cx);
                cx.notify();
            })
        })
        .detach();
    }
}
