//! What the window shows and the actions behind its buttons. No drawing here.
//!
//! This file holds the state, the server list and the environment check. The rest of the actions
//! are in `play`, `settings`, `storage`, `combat` and `updates`.

mod combat;
mod play;
mod settings;
mod storage;
mod updates;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::channel::oneshot;
use gpui_kit::*;
use ro_launcher_app::api::{self, PlayTarget};
use ro_launcher_app::host::ExitEvent;
use ro_launcher_app::models::dependency::{DependencyStatus, InputAccess};
use ro_launcher_app::models::game_client::GameClientSnapshot;
use ro_launcher_app::models::installation::InstallationDraft;
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::runner::RunnerInfo;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::settings::AppSettings;
use ro_launcher_app::models::storage::StorageNotice;
use ro_launcher_app::models::update::UpdatePhase;
use ro_launcher_app::updater::ReleaseChannel;

use crate::backend::{Answer, Backend, Census};
use crate::inbox::{Inbox, MAX_LOG_LINES, Mail};
use crate::saves::{Delivered, Unsaved};
use combat::Combat;
pub use play::Rebuild;
pub use storage::Storage;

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
    /// With the answer it had before, if this server had one: it is still what is on screen.
    Checking(Option<Box<DependencyStatus>>),
    Known(Box<DependencyStatus>),
    Failed(String),
}

/// What came out of asking for the permissions again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputCheck {
    Idle,
    /// With the question it waits for: an earlier one has nothing to say here any more.
    Checking(u64),
    Unchanged,
    /// `reopen`: a game was already open, so it has to be opened again.
    Granted {
        reopen: bool,
    },
}

/// What the list says about a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Unknown,
    Checking,
    Ready,
    /// A preparation solves it.
    Unprepared,
    /// The player has to solve something first.
    Blocked,
    Playing,
}

impl Standing {
    pub fn of(status: &DependencyStatus) -> Self {
        if status.ready_to_launch {
            Self::Ready
        } else if status.can_setup {
            Self::Unprepared
        } else {
            Self::Blocked
        }
    }
}

pub struct Launcher {
    pub backend: Backend,
    pub servers: Vec<ServerConfig>,
    pub selected: Option<String>,
    pub settings: Option<AppSettings>,
    pub runners: Vec<RunnerInfo>,
    pub clients: Vec<GameClientSnapshot>,
    pub environment: Environment,
    /// The combat tools' permissions. They are the same for every server, so they stay on screen
    /// while one is being checked.
    pub input: InputAccess,
    pub input_check: InputCheck,
    /// The latest question that says something about them, and the one `input` comes from.
    input_asked: u64,
    input_seen: u64,
    /// Last answer for each server since the settings changed.
    standings: HashMap<String, Standing>,
    pub activity: Activity,
    /// The server being prepared. The player may be looking at another one.
    preparing: Option<String>,
    pub progress: Option<ProgressEvent>,
    /// How the latest installation of a game is going; its operation is the installation.
    installing: Option<ProgressEvent>,
    pub error: Option<String>,
    /// Why the latest changes are only on screen. They wait to be written again.
    pub unsaved: Option<String>,
    /// The latest save, the latest that ended, and the latest that reached the disk.
    save_asked: u64,
    save_ended: u64,
    save_written: u64,
    pub logs: VecDeque<String>,
    /// How many lines were ever logged, so the window can tell when there are new ones.
    pub logged: usize,
    /// Runs of the game recorded on this computer.
    pub observations: usize,
    /// What the environments take on disk, while the player is looking at it.
    pub storage: Option<Storage>,
    pub combat: Combat,
    /// Where a new version of the launcher stands. `None` until the first answer.
    pub update: Option<UpdatePhase>,
    channel: Result<Arc<ReleaseChannel>, String>,
    operation: String,
    /// Cleared when the selection changes, so a pending preparation does not start building.
    wanted: Arc<AtomicBool>,
    /// Latest requests; an older answer arriving late is ignored.
    check: u64,
    survey: u64,
    census: u64,
    /// Another look at the running tools is already on its way.
    rechecking: bool,
}

/// What was read from the disk when the window opened.
pub(crate) struct Loaded {
    pub servers: Vec<ServerConfig>,
    pub settings: AppSettings,
    pub runners: Vec<RunnerInfo>,
    pub notices: Vec<StorageNotice>,
}

/// Closing the window gives up on whatever was still being prepared.
impl Drop for Launcher {
    fn drop(&mut self) {
        self.wanted.store(false, Ordering::Release);
    }
}

impl Launcher {
    /// Knows nothing and asks for nothing until `start`.
    pub fn new(backend: Backend) -> Self {
        Self {
            backend,
            servers: Vec::new(),
            selected: None,
            settings: None,
            runners: Vec::new(),
            clients: Vec::new(),
            environment: Environment::Unknown,
            input: InputAccess::GRANTED,
            input_check: InputCheck::Idle,
            input_asked: 0,
            input_seen: 0,
            standings: HashMap::new(),
            activity: Activity::Loading,
            preparing: None,
            progress: None,
            installing: None,
            error: None,
            unsaved: None,
            save_asked: 0,
            save_ended: 0,
            save_written: 0,
            logs: VecDeque::new(),
            logged: 0,
            observations: 0,
            storage: None,
            combat: Combat::new(),
            update: None,
            channel: Err("El actualizador todavía no está listo".into()),
            operation: String::new(),
            wanted: Arc::new(AtomicBool::new(true)),
            check: 0,
            survey: 0,
            census: 0,
            rechecking: false,
        }
    }

    pub fn start(&mut self, inbox: Inbox, cx: &mut Context<Self>) {
        self.channel = self.backend.release_channel();
        self.listen(inbox, cx);
        self.load(cx);
        self.check_update(cx);
    }

    pub(crate) fn listen(&self, mut inbox: Inbox, cx: &mut Context<Self>) {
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
            if !ours {
                self.installing = Some(progress);
            } else if self.activity == Activity::Preparing {
                self.progress = Some(progress);
            }
        }
        if self
            .combat
            .receive(mail.autopot, mail.autobuff, mail.spammer)
        {
            self.recheck_tools(cx);
        }
        if mail.update.is_some() {
            self.update = mail.update;
        }
        for exit in mail.exits {
            self.report_exit(exit, cx);
        }
        if mail.clients_changed {
            self.refresh_clients(cx);
        }
        cx.notify();
    }

    pub fn installation_progress(&self, id: &str) -> Option<&ProgressEvent> {
        let theirs = |progress: &&ProgressEvent| progress.operation_id.as_deref() == Some(id);
        self.installing.as_ref().filter(theirs)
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

    fn report_exit(&mut self, exit: ExitEvent, cx: &mut Context<Self>) {
        self.recount_observations(cx);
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
    pub(crate) fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        self.census += 1;
        let census = self.census;
        let request = self.backend.census();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if census == this.census {
                    this.take_census(result);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    pub(crate) fn take_census(&mut self, result: Result<Census, String>) {
        match result {
            Ok((clients, running)) => {
                self.combat.follow(&clients, &running);
                self.clients = clients;
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        self.activity = Activity::Loading;
        self.error = None;
        // Known before the first server is shown, so that asking for them later moves nothing.
        let input = self.backend.check_input();
        let request = self.backend.run(|app, _| async move {
            let settings = api::load_settings(&app).await?;
            let runners = api::list_runners().await?;
            let servers = api::list_servers(&app)?;
            Ok(Loaded {
                servers,
                settings,
                runners,
                notices: api::take_storage_notices(&app)?,
            })
        });
        cx.spawn(async move |this, cx| {
            let (result, input) = futures::join!(request, input);
            this.update(cx, |this, cx| {
                let read = result.is_ok();
                this.finish_loading(result, input, cx);
                if read {
                    this.count_observations(cx);
                }
            })
        })
        .detach();
    }

    pub(crate) fn finish_loading(
        &mut self,
        result: Result<Loaded, String>,
        input: Result<InputAccess, String>,
        cx: &mut Context<Self>,
    ) {
        self.activity = Activity::Idle;
        match input {
            Ok(input) => self.input = input,
            Err(error) => self.log(error),
        }
        match result {
            Ok(loaded) => {
                for notice in loaded.notices {
                    self.log(notice.message);
                }
                self.selected = loaded.servers.first().map(|server| server.id.clone());
                self.servers = loaded.servers;
                self.settings = Some(loaded.settings);
                self.runners = loaded.runners;
                self.check_environment(cx);
            }
            Err(error) => {
                self.error = Some(format!("No se pudieron cargar tus datos: {error}"));
            }
        }
        cx.notify();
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

    pub fn is_preparing(&self, server: &str) -> bool {
        self.activity == Activity::Preparing && self.preparing.as_deref() == Some(server)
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
        self.environment = Environment::Unknown;
        self.input_check = InputCheck::Idle;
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
        let earlier = match std::mem::replace(&mut self.environment, Environment::Unknown) {
            Environment::Known(status) => Some(status),
            Environment::Checking(earlier) => earlier,
            Environment::Unknown | Environment::Failed(_) => None,
        };
        self.environment = Environment::Checking(earlier);
        self.input_asked += 1;
        let asked = self.input_asked;
        let id = target.server.id.clone();
        let request = self
            .backend
            .check_server(target.server, target.default_runner);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if check == this.check {
                    this.standings.insert(id, standing(&result));
                    this.environment = match result {
                        Ok(status) => {
                            let same = this.input == status.input;
                            let waiting = matches!(this.input_check, InputCheck::Checking(_));
                            if this.see_input(asked, status.input.clone()) && !same && !waiting {
                                this.input_check = InputCheck::Idle;
                            }
                            Environment::Known(Box::new(status))
                        }
                        Err(error) => Environment::Failed(error),
                    };
                    this.survey(cx);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// Looks at the permissions again without touching what is known about the server.
    pub fn check_input(&mut self, cx: &mut Context<Self>) {
        self.input_asked += 1;
        let asked = self.input_asked;
        self.input_check = InputCheck::Checking(asked);
        let reopen = self.playing().is_some();
        cx.notify();
        let request = self.backend.check_input();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                let waited = this.input_check == InputCheck::Checking(asked);
                match result {
                    Ok(input) => {
                        let same = input == this.input;
                        let given = input.step.is_none();
                        // What a later question already found out may say the same.
                        let seen = this.see_input(asked, input) || same;
                        if !waited {
                            cx.notify();
                            return;
                        }
                        this.input_check = if !seen {
                            InputCheck::Idle
                        } else if given && !reopen && this.playing().is_some() {
                            // The game opened meanwhile, so there is nothing to do about it.
                            InputCheck::Idle
                        } else if given {
                            InputCheck::Granted { reopen }
                        } else if same {
                            InputCheck::Unchanged
                        } else {
                            InputCheck::Idle
                        };
                    }
                    Err(error) if waited => {
                        this.input_check = InputCheck::Idle;
                        this.error = Some(error);
                    }
                    Err(error) => this.log(error),
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Keeps the permissions unless they were asked for before the ones already known.
    fn see_input(&mut self, asked: u64, input: InputAccess) -> bool {
        if asked < self.input_seen {
            return false;
        }
        self.input_seen = asked;
        self.input = input;
        true
    }

    /// Checks the servers nobody asked about yet, one at a time, so the list can tell them apart.
    fn survey(&mut self, cx: &mut Context<Self>) {
        self.survey += 1;
        let survey = self.survey;
        let Some(settings) = &self.settings else {
            return;
        };
        let runner = settings.default_runner.clone();
        let pending = |server: &&ServerConfig| !self.standings.contains_key(&server.id);
        let Some(server) = self.servers.iter().find(pending).cloned() else {
            return;
        };
        let id = server.id.clone();
        let request = self.backend.check_server(server, runner);
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                if survey == this.survey {
                    this.standings.insert(id, standing(&result));
                    this.survey(cx);
                    cx.notify();
                }
            })
        })
        .detach();
    }

    /// The runner or the servers changed: nothing known about them counts any more.
    fn forget_standings(&mut self) {
        self.survey += 1;
        self.standings.clear();
    }

    /// It was just built or repaired: what was wrong before must not be shown again.
    fn forget_environment(&mut self, server: &str) {
        self.standings.remove(server);
        if self.selected.as_deref() == Some(server) {
            self.environment = Environment::Unknown;
        }
    }

    pub fn selected_standing(&self) -> Standing {
        self.selected
            .as_deref()
            .map_or(Standing::Unknown, |server| self.standing(server))
    }

    pub fn standing(&self, server: &str) -> Standing {
        if self.is_playing(server) {
            Standing::Playing
        } else if let Some(standing) = self.standings.get(server) {
            *standing
        } else if self.selected.as_deref() == Some(server)
            && matches!(self.environment, Environment::Checking(_))
        {
            Standing::Checking
        } else {
            Standing::Unknown
        }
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
        edit(&mut servers[index]);
        servers[index].validate_executable_available()?;
        let server = servers[index].clone();
        let id = server.id.clone();
        self.save_servers(servers, Some(id), Unsaved::put(server), cx);
        Ok(())
    }

    /// Turns a finished installation into a server. The launcher owns this, not the page that asked:
    /// the server must show up even if the page was closed or the last step failed.
    pub fn finish_installation(
        &mut self,
        draft: InstallationDraft,
        executable: String,
        patcher: Option<String>,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (reply, answer) = oneshot::channel();
        if self.busy() || !self.loaded() {
            let _ = reply.send(Err(BUSY.into()));
            return answer;
        }
        self.activity = Activity::Saving;
        let request = self.backend.run(|app, _| async move {
            let result = api::confirm_installation(&app, draft.id, executable, patcher).await;
            let mut servers = api::list_servers(&app)?;
            servers.retain(|server| server.id == draft.server_id);
            Ok((result.map(|_| ()), servers.pop()))
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, added) = match request.await {
                Ok((result, added)) => (result, added),
                Err(error) => (Err(error), None),
            };
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                let known = |id: &str| this.servers.iter().any(|server| server.id == id);
                if let Some(server) = added.filter(|server| !known(&server.id)) {
                    let id = server.id.clone();
                    this.servers.push(server);
                    this.select(id, cx);
                }
                cx.notify();
            })
            .ok();
            let _ = reply.send(result);
        })
        .detach();
        answer
    }

    /// Saves without holding the window up.
    fn write(&mut self, unsaved: Unsaved, cx: &mut Context<Self>) {
        let reaches_tools = unsaved.tools.is_some();
        let request = self.backend.save(unsaved);
        self.follow_save(request, reaches_tools, cx);
    }

    /// Tries to write again what is only on screen.
    pub fn save_again(&mut self, cx: &mut Context<Self>) {
        let request = self.backend.save_again();
        self.follow_save(request, true, cx);
    }

    fn follow_save(
        &mut self,
        request: Answer<Option<Delivered>>,
        reaches_tools: bool,
        cx: &mut Context<Self>,
    ) {
        self.save_asked += 1;
        let save = self.save_asked;
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.take_save(save, result);
                if reaches_tools {
                    this.refresh_clients(cx);
                }
                cx.notify();
            })
        })
        .detach();
    }

    /// Each save writes everything that was waiting, so one that worked settles the earlier ones.
    fn take_save(&mut self, save: u64, result: Result<Option<Delivered>, String>) {
        self.save_ended = self.save_ended.max(save);
        match result {
            Ok(delivered) => {
                self.save_written = self.save_written.max(save);
                // The news of a later failure may have come before this one.
                if !self.backend.has_unsaved() {
                    self.unsaved = None;
                }
                if let Some(delivered) = delivered {
                    self.combat.keep_failures(delivered);
                }
            }
            Err(error) if self.save_written < save => self.unsaved = Some(error),
            Err(_) => {}
        }
    }

    /// What only the window knows is lost by restarting, and is not looked after by a preparation: it
    /// could delete the game of a server that did not reach the disk.
    fn refuse_unsaved(&mut self, cx: &mut Context<Self>) -> bool {
        const FIRST: &str = "Guárdalos antes de continuar.";
        let Some(why) = &mut self.unsaved else {
            return false;
        };
        // Said next to the button that solves it: an error would cover it.
        if !why.starts_with(FIRST) {
            *why = format!("{FIRST} {why}");
        }
        cx.notify();
        true
    }

    /// Whether everything the player changed is on disk, as far as the window knows.
    pub fn saved(&self) -> bool {
        self.unsaved.is_none() && self.save_asked == self.save_ended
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
        self.save_servers(servers, selected, Unsaved::removed(id.into()), cx);
    }

    /// Adding or removing keeps the window busy until it is on disk, because playing needs it.
    fn save_servers(
        &mut self,
        servers: Vec<ServerConfig>,
        selected: Option<String>,
        unsaved: Unsaved,
        cx: &mut Context<Self>,
    ) {
        if self.busy() {
            return;
        }
        self.activity = Activity::Saving;
        self.error = None;
        self.servers = servers;
        if self.selected != selected {
            self.selected = selected;
            self.environment = Environment::Unknown;
        }
        let request = self.backend.save(unsaved);
        self.save_asked += 1;
        let save = self.save_asked;
        self.finish_save(
            async { Ok(request.await) },
            move |this, result| this.take_save(save, result),
            cx,
        );
    }

    fn finish_save<T: 'static>(
        &mut self,
        request: impl Future<Output = Result<T, String>> + 'static,
        apply: impl FnOnce(&mut Self, T) + 'static,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                this.activity = Activity::Idle;
                match result {
                    Ok(answer) => apply(this, answer),
                    Err(error) => this.error = Some(error),
                }
                // Also after a failure: what was known belongs to the previous settings.
                this.forget_standings();
                this.check_environment(cx);
                this.refresh_storage(cx);
                cx.notify();
            })
        })
        .detach();
    }
}

fn standing(result: &Result<DependencyStatus, String>) -> Standing {
    result.as_ref().map_or(Standing::Unknown, Standing::of)
}
