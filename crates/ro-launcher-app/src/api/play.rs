//! What happens between pressing "Jugar" and a running client, shared by every host.
//!
//! Preparing and launching are two operations on purpose: a freshly prepared environment never
//! starts the game, because the user must first run the patcher or OpenSetup.

use async_trait::async_trait;

use crate::application::Application;
use crate::host::AppHost;
use crate::models::dependency::DependencyStatus;
use crate::models::environment::LaunchReadiness;
use crate::models::game_client::GameClientSnapshot;
use crate::models::launch::LaunchValues;
use crate::models::server::ServerConfig;
use crate::utils::emit_log_opt;

const CHANGED: &str = "La configuración del servidor o del runner cambió; vuelve a intentarlo";
const INCOMPLETE: &str = "El entorno siguió incompleto después de configurarlo";
const NOT_REPAIRABLE: &str = "El entorno no está listo y no puede repararse automáticamente";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preparation {
    /// Nothing had to be changed: the game may start now.
    Ready,
    /// The environment was just built. The user decides when to play.
    Prepared,
}

/// The server and global runner the user is looking at. It must still be what is saved when the
/// operation acts on it.
#[derive(Debug, Clone)]
pub struct PlayTarget {
    pub server: ServerConfig,
    pub default_runner: String,
}

impl PlayTarget {
    fn runner(&self) -> Option<String> {
        Some(self.default_runner.clone()).filter(|runner| !runner.trim().is_empty())
    }

    /// Combat tools may be edited while a client starts; nothing else may.
    fn launches_like(&self, server: &ServerConfig, default_runner: &str) -> bool {
        let mut saved = server.clone();
        saved.autopot = self.server.autopot.clone();
        saved.autobuff = self.server.autobuff.clone();
        saved.spammer = self.server.spammer.clone();
        let own_runner = saved
            .runner
            .as_deref()
            .is_some_and(|runner| !runner.trim().is_empty());
        (own_runner || self.default_runner == default_runner)
            && serde_json::to_value(&saved).ok() == serde_json::to_value(&self.server).ok()
    }

    fn ensure_saved(&self, state: &Application) -> Result<(), String> {
        let servers = state.servers.list(&state.notices)?;
        let settings = state.settings.load(&state.notices)?;
        servers
            .iter()
            .any(|server| {
                server.id == self.server.id && self.launches_like(server, &settings.default_runner)
            })
            .then_some(())
            .ok_or_else(|| CHANGED.to_string())
    }
}

/// Checks the environment and builds it if needed. `wanted` turns false when the user moved on; it
/// is honoured until the build starts, never in the middle of it.
pub async fn prepare_play(
    app: AppHost,
    state: &Application,
    target: &PlayTarget,
    operation_id: String,
    wanted: impl Fn() -> bool + Send + Sync,
) -> Result<Preparation, String> {
    prepare(&BackendSteps {
        app,
        state,
        target,
        operation_id,
        wanted,
    })
    .await
}

/// Deletes and builds again the environment at `path`, which the player confirmed.
pub async fn rebuild_environment(
    app: AppHost,
    state: &Application,
    target: &PlayTarget,
    path: String,
    operation_id: String,
) -> Result<(), String> {
    target.ensure_saved(state)?;
    super::prefix::reset_prefix(
        app,
        state,
        Some(target.server.clone()),
        target.runner(),
        Some(operation_id),
        Some(path),
    )
    .await
}

/// Installs what an existing environment lacks. Deletes nothing.
pub async fn repair_environment(
    app: AppHost,
    state: &Application,
    target: &PlayTarget,
    operation_id: String,
) -> Result<(), String> {
    target.ensure_saved(state)?;
    super::prefix::setup_prefix(
        app,
        state,
        Some(target.server.clone()),
        target.runner(),
        Some(operation_id),
    )
    .await
}

pub async fn launch_prepared(
    app: AppHost,
    state: &Application,
    target: &PlayTarget,
    client_id: String,
    values: LaunchValues,
) -> Result<GameClientSnapshot, String> {
    target.ensure_saved(state)?;
    super::launcher::launch_game(
        app,
        state,
        client_id,
        target.server.clone(),
        target.runner(),
        Some(values),
    )
    .await
}

struct Readiness {
    ready: bool,
    can_setup: bool,
    reason: Option<String>,
    location: String,
    audio_warning: Option<String>,
}

impl From<DependencyStatus> for Readiness {
    fn from(status: DependencyStatus) -> Self {
        let blocked = status
            .environment
            .filter(|environment| environment.launch == LaunchReadiness::Blocked)
            .map(|environment| {
                environment
                    .issues
                    .into_iter()
                    .filter(|issue| {
                        issue.severity == crate::models::dependency::RuntimeCheckSeverity::Error
                    })
                    .map(|issue| issue.title)
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .filter(|titles| !titles.is_empty());
        Self {
            ready: status.ready_to_launch,
            can_setup: status.can_setup,
            reason: blocked.or(status.runner_warning).or(status.prefix_warning),
            location: format!("{} en {}", status.prefix_scope, status.prefix_path),
            audio_warning: status.audio_warning,
        }
    }
}

#[async_trait]
trait Steps: Sync {
    async fn check(&self) -> Result<Readiness, String>;
    async fn build(&self) -> Result<(), String>;
    /// The target is still what is saved and what the user wants.
    fn ensure_current(&self) -> Result<(), String>;
    fn log(&self, line: String);
}

async fn prepare(steps: &impl Steps) -> Result<Preparation, String> {
    steps.ensure_current()?;
    let before = steps.check().await?;
    steps.ensure_current()?;
    if let Some(warning) = before.audio_warning {
        steps.log(warning);
    }
    if before.ready {
        return Ok(Preparation::Ready);
    }
    if !before.can_setup {
        return Err(before.reason.unwrap_or_else(|| NOT_REPAIRABLE.into()));
    }
    steps.log(format!("Configurando entorno {}...", before.location));
    steps.build().await?;
    steps.ensure_current()?;
    let after = steps.check().await?;
    steps.ensure_current()?;
    if !after.ready {
        return Err(after.reason.unwrap_or_else(|| INCOMPLETE.into()));
    }
    steps.log(
        "Entorno listo. Antes de jugar, abre el patcher si hay actualizaciones y configura OpenSetup."
            .into(),
    );
    Ok(Preparation::Prepared)
}

struct BackendSteps<'a, W> {
    app: AppHost,
    state: &'a Application,
    target: &'a PlayTarget,
    operation_id: String,
    wanted: W,
}

#[async_trait]
impl<W: Fn() -> bool + Send + Sync> Steps for BackendSteps<'_, W> {
    async fn check(&self) -> Result<Readiness, String> {
        super::check_dependencies(
            self.app.clone(),
            Some(self.target.server.clone()),
            self.target.runner(),
        )
        .await
        .map(Readiness::from)
    }

    async fn build(&self) -> Result<(), String> {
        super::prefix::setup_prefix(
            self.app.clone(),
            self.state,
            Some(self.target.server.clone()),
            self.target.runner(),
            Some(self.operation_id.clone()),
        )
        .await
    }

    fn ensure_current(&self) -> Result<(), String> {
        if !(self.wanted)() {
            return Err(CHANGED.into());
        }
        self.target.ensure_saved(self.state)
    }

    fn log(&self, line: String) {
        emit_log_opt(Some(&self.app), line);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Script {
        checks: Mutex<VecDeque<Readiness>>,
        /// How many times the target is still current before it changes.
        current_for: Option<usize>,
        build_error: Option<&'static str>,
        calls: Mutex<Vec<&'static str>>,
    }

    impl Script {
        fn new(checks: impl IntoIterator<Item = Readiness>) -> Self {
            Self {
                checks: Mutex::new(checks.into_iter().collect()),
                ..Default::default()
            }
        }

        async fn run(&self) -> (Result<Preparation, String>, Vec<&'static str>) {
            let result = prepare(self).await;
            let mut calls = self.calls.lock().unwrap().clone();
            calls.retain(|call| *call != "current");
            (result, calls)
        }
    }

    #[async_trait]
    impl Steps for Script {
        async fn check(&self) -> Result<Readiness, String> {
            self.calls.lock().unwrap().push("check");
            Ok(self.checks.lock().unwrap().pop_front().unwrap())
        }

        async fn build(&self) -> Result<(), String> {
            self.calls.lock().unwrap().push("build");
            self.build_error.map_or(Ok(()), |error| Err(error.into()))
        }

        fn ensure_current(&self) -> Result<(), String> {
            let mut calls = self.calls.lock().unwrap();
            let asked = calls.iter().filter(|call| **call == "current").count();
            calls.push("current");
            if self.current_for.is_some_and(|limit| asked >= limit) {
                return Err(CHANGED.into());
            }
            Ok(())
        }

        fn log(&self, _: String) {}
    }

    fn readiness(ready: bool, can_setup: bool) -> Readiness {
        Readiness {
            ready,
            can_setup,
            reason: None,
            location: "isolated en /tmp/prefix".into(),
            audio_warning: None,
        }
    }

    #[tokio::test]
    async fn a_ready_environment_is_not_touched() {
        let (result, calls) = Script::new([readiness(true, true)]).run().await;
        assert_eq!(result, Ok(Preparation::Ready));
        assert_eq!(calls, ["check"]);
    }

    #[tokio::test]
    async fn a_missing_environment_is_built_and_checked_again() {
        let script = Script::new([readiness(false, true), readiness(true, true)]);
        let (result, calls) = script.run().await;
        assert_eq!(result, Ok(Preparation::Prepared));
        assert_eq!(calls, ["check", "build", "check"]);
    }

    #[tokio::test]
    async fn an_environment_that_cannot_be_repaired_is_never_built() {
        let mut blocked = readiness(false, false);
        blocked.reason = Some("Falta Wine".into());
        let (result, calls) = Script::new([blocked]).run().await;
        assert_eq!(result, Err("Falta Wine".into()));
        assert_eq!(calls, ["check"]);
    }

    #[tokio::test]
    async fn moving_on_during_the_check_prevents_the_build() {
        let mut script = Script::new([readiness(false, true)]);
        script.current_for = Some(1);
        let (result, calls) = script.run().await;
        assert_eq!(result, Err(CHANGED.into()));
        assert_eq!(calls, ["check"]);
    }

    #[tokio::test]
    async fn a_change_during_the_build_is_reported_instead_of_ready() {
        let mut script = Script::new([readiness(false, true), readiness(true, true)]);
        script.current_for = Some(2);
        let (result, calls) = script.run().await;
        assert_eq!(result, Err(CHANGED.into()));
        assert_eq!(calls, ["check", "build"]);
    }

    #[tokio::test]
    async fn a_failed_or_incomplete_build_is_never_ready() {
        let mut failed = Script::new([readiness(false, true)]);
        failed.build_error = Some("winetricks falló");
        assert_eq!(failed.run().await.0, Err("winetricks falló".into()));

        let incomplete = Script::new([readiness(false, true), readiness(false, true)]);
        assert_eq!(incomplete.run().await.0, Err(INCOMPLETE.into()));
    }

    #[test]
    fn only_what_affects_the_launch_makes_a_target_stale() {
        let server = ServerConfig::new("Prueba", "/games/Ragexe.exe");
        let target = PlayTarget {
            server: server.clone(),
            default_runner: "/a/proton".into(),
        };
        assert!(target.launches_like(&server, "/a/proton"));
        assert!(!target.launches_like(&server, "/b/proton"));

        let mut tools = server.clone();
        tools.spammer.keys = vec!["F9".into()];
        assert!(target.launches_like(&tools, "/a/proton"));

        let mut moved = server.clone();
        moved.executable_path = "/other/Ragexe.exe".into();
        assert!(!target.launches_like(&moved, "/a/proton"));

        let mut own = server;
        own.runner = Some("/own/proton".into());
        let target = PlayTarget {
            server: own.clone(),
            default_runner: "/a/proton".into(),
        };
        assert!(target.launches_like(&own, "/b/proton"));
    }
}
