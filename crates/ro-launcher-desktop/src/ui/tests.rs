//! The window as the player finds it: it is drawn, clicked and asked where things are. The answers
//! of the system come from a script, so nothing here reads the disk or waits for real time.

// `gpui_kit::*` brings its own `test`, which needs this one.
use core::prelude::v1::test;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::base::test_support::{TextSnapshot, texts};
use gpui_kit::test::{TestQueryExt, TestWindowExt};
use gpui_kit::*;
use ro_launcher_app::api::{CombatTool, Preparation};
use ro_launcher_app::host::{AppEvent, LogEvent};
use ro_launcher_app::models::autopot::AutopotStatusEvent;
use ro_launcher_app::models::dependency::{
    DependencyStatus, InputAccess, InputStep, RuntimeCheckSeverity,
};
use ro_launcher_app::models::disk::{DiskSize, EnvironmentUse, StoredEnvironment};
use ro_launcher_app::models::environment::{
    EnvironmentAction, EnvironmentAssessment, EnvironmentDomain, EnvironmentIntent,
    EnvironmentIssue, HostFamily, LaunchReadiness,
};
use ro_launcher_app::models::game_client::{GameClientSnapshot, GameClientStatus};
use ro_launcher_app::models::memory::MemoryAccess;
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::runner::RunnerInfo;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::{
    ClientDiagnostics, DgVoodooStatus, ServerToolsStatus, ToolInfo,
};
use ro_launcher_app::models::settings::AppSettings;
use ro_tools_core::AutobuffRule;

use super::Shell;
use crate::backend::Backend;
use crate::inbox::pair;
use crate::installations::Installations;
use crate::launcher::{Activity, Launcher, Loaded};
use crate::script::{DRAWN, Script};

const WIDE: Size<Pixels> = size(px(1280.), px(860.));
const SMALL: Size<Pixels> = size(px(940.), px(620.));

/// An open window with nobody behind it but the test.
struct Stage<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    launcher: Entity<Launcher>,
    script: Arc<Script>,
}

impl<'a> Stage<'a> {
    /// Still reading the servers from the disk.
    fn open(cx: &'a mut TestAppContext, size: Size<Pixels>) -> Self {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::theme::apply(cx);
            super::install_questions(cx);
            cx.set_reduce_motion(true);
        });
        let (backend, script) = Backend::scripted();
        let installations = cx.new(|_| Installations::new(backend.clone()));
        let launcher = cx.new(|_| Launcher::new(backend));
        let shown = launcher.clone();
        let window = cx.open_window(size, |window, cx| {
            let shell = cx.new(|cx| Shell::new(shown, installations, window, cx));
            gpui_kit::base::Root::new(shell, window, cx)
        });
        Self {
            window: window.into(),
            launcher,
            script,
            cx,
        }
    }

    /// The servers were read. The first one is on screen and being checked.
    fn load(&mut self, servers: &[&str], input: InputAccess) {
        self.load_servers(servers.iter().map(|name| server(name)).collect(), input);
    }

    fn load_servers(&mut self, servers: Vec<ServerConfig>, input: InputAccess) {
        let loaded = Loaded {
            servers,
            settings: AppSettings {
                default_runner: "/runner".into(),
                rich_presence_enabled: false,
            },
            runners: vec![RunnerInfo {
                id: "runner".into(),
                name: "Runner".into(),
                path: "/runner".into(),
            }],
            notices: Vec::new(),
        };
        self.launcher(|launcher, cx| launcher.finish_loading(Ok(loaded), Ok(input), cx));
    }

    /// Two servers that can be played. The first one is on screen.
    fn ready(cx: &'a mut TestAppContext) -> Self {
        let mut stage = Self::open(cx, WIDE);
        stage.load(&["a", "b"], InputAccess::GRANTED);
        for name in ["a", "b"] {
            stage.check(name, Ok(playable(InputAccess::GRANTED)));
        }
        stage.script.tools.take("a").send(Ok(tools()));
        stage
    }

    /// Answers the oldest check of a server.
    fn check(&mut self, name: &str, answer: Result<DependencyStatus, String>) {
        self.cx.run_until_parked();
        self.script.checks.take(name).send(answer);
        self.cx.run_until_parked();
    }

    fn launcher<R>(&mut self, act: impl FnOnce(&mut Launcher, &mut Context<Launcher>) -> R) -> R {
        self.launcher.update(self.cx, act)
    }

    /// The game that was asked for is open.
    fn open_game(&mut self, asked: &str, client: GameClientSnapshot) {
        self.cx.run_until_parked();
        let census = (vec![client.clone()], Vec::new());
        let answer = Ok((Ok(client), Ok(census)));
        self.script.launches.take(asked).send(answer);
        self.cx.run_until_parked();
    }

    /// What the backend says is open.
    fn playing(&mut self, clients: &[GameClientSnapshot], running: &[CombatTool]) {
        let census = (clients.to_vec(), running.to_vec());
        self.launcher(|launcher, cx| {
            launcher.activity = Activity::Idle;
            launcher.take_census(Ok(census));
            cx.notify();
        });
    }

    /// Lets every answer arrive and looks at the result.
    fn look<R>(&mut self, look: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx.run_until_parked();
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                look(window, cx)
            })
            .unwrap()
    }

    fn click(&mut self, id: &'static str) {
        self.look(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
    }

    fn shows(&mut self, id: &'static str) -> bool {
        self.look(|window, _| window.try_find(id).is_some_and(|found| found.visible()))
    }

    fn reads(&mut self, words: &str) -> bool {
        let said = |found: &TextSnapshot| found.visible() && found.text().contains(words);
        self.look(|window, _| texts(window).iter().any(said))
    }

    fn label(&mut self, id: &'static str) -> String {
        self.look(|window, _| window.find(id).label().unwrap_or_default().to_string())
    }

    /// Types over what a field had.
    fn fill(&mut self, label: &str, text: &str) {
        self.look(|window, cx| {
            let found = window.find_by_label(label);
            let own = |id: &&ElementId| matches!(id, ElementId::NamedInteger(..));
            let field = found.path().iter().rfind(own).unwrap().clone();
            window.click(field, cx);
            window.press("ctrl-a", cx);
            window.input(text, cx);
        });
    }

    fn asks(&mut self, label: &str) -> bool {
        self.look(|window, _| window.try_find_by_label(label).is_some())
    }

    fn disabled(&mut self, id: impl Into<ElementId>) -> bool {
        self.look(|window, _| window.find(id).disabled() == Some(true))
    }

    fn places<const N: usize>(&mut self, ids: [&'static str; N]) -> [Bounds<Pixels>; N] {
        self.look(|window, _| ids.map(|id| window.find(id).bounds()))
    }
}

/// Something was asked and the test never noticed.
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            // The last answer may have led to another question.
            self.cx.run_until_parked();
            let script = &self.script;
            assert_eq!(script.input.waiting(), [""; 0]);
            assert_eq!(script.checks.waiting(), [""; 0]);
            assert_eq!(script.tools.waiting(), [""; 0]);
            assert_eq!(script.preparations.waiting(), [""; 0]);
            assert_eq!(script.launches.waiting(), [""; 0]);
            assert_eq!(script.censuses.waiting(), [""; 0]);
            assert_eq!(script.saves.waiting(), [""; 0]);
            assert_eq!(script.environments.waiting(), [""; 0]);
            assert_eq!(script.sizes.waiting(), [""; 0]);
        }
    }
}

fn server(name: &str) -> ServerConfig {
    ServerConfig {
        id: name.into(),
        ..ServerConfig::new(name, "/games/client.exe")
    }
}

fn client(id: &str, server: &str) -> GameClientSnapshot {
    GameClientSnapshot {
        client_id: id.into(),
        server_id: server.into(),
        server_name: server.into(),
        status: GameClientStatus::Running,
        pid: Some(1),
        memory_access: Some(MemoryAccess::ProcessVmReadv),
        profile_memory: None,
    }
}

fn playable(input: InputAccess) -> DependencyStatus {
    DependencyStatus {
        audio_warning: None,
        input,
        prefix_warning: None,
        runner_kind: "wine".into(),
        runner_warning: None,
        prefix_path: "/prefix".into(),
        prefix_scope: "server".into(),
        ready_to_launch: true,
        can_setup: true,
        can_reset: true,
        checks: Vec::new(),
        environment: None,
    }
}

/// A preparation would solve it.
fn unprepared() -> DependencyStatus {
    DependencyStatus {
        ready_to_launch: false,
        ..playable(InputAccess::GRANTED)
    }
}

/// The player has to solve something first.
fn blocked() -> DependencyStatus {
    DependencyStatus {
        can_setup: false,
        environment: Some(EnvironmentAssessment {
            launch: LaunchReadiness::Blocked,
            issues: vec![EnvironmentIssue {
                code: "runner".into(),
                domain: EnvironmentDomain::Runner,
                severity: RuntimeCheckSeverity::Error,
                affects: vec![EnvironmentIntent::Launch],
                title: "Falta el runner".into(),
                message: "No está donde estaba".into(),
                remediation: None,
            }],
            actions: vec![EnvironmentAction::HostGuide {
                family: HostFamily::Other,
                packages: vec!["wine".into()],
            }],
        }),
        ..unprepared()
    }
}

fn tools() -> ServerToolsStatus {
    let missing = ToolInfo {
        found: false,
        path: None,
        label: None,
    };
    let found = ToolInfo {
        found: true,
        path: Some("/games/setup.exe".into()),
        label: Some("setup.exe".into()),
    };
    ServerToolsStatus {
        game_dir: "/games".into(),
        open_setup: found.clone(),
        patcher: found,
        dgvoodoo: DgVoodooStatus {
            cpl: missing.clone(),
            d3dimm_dll: missing.clone(),
            ddraw_dll: missing.clone(),
            conf: missing,
            configured: false,
            needs_install: false,
            can_auto_install: false,
            can_uninstall: false,
            issues: Vec::new(),
        },
        diagnostics: ClientDiagnostics::default(),
    }
}

fn progress() -> ProgressEvent {
    ProgressEvent {
        step: "Descargando un componente con un nombre bastante largo".into(),
        percent: 40,
        operation_id: None,
    }
}

fn no_permission() -> InputAccess {
    InputAccess {
        can_press: false,
        can_see_keyboard: false,
        step: Some(InputStep::Run {
            commands: vec!["sudo usermod -aG input player".into()],
            restart: false,
            exposes_keyboard: true,
        }),
    }
}

/// It was lost once: the tools were off and nothing said why.
#[gpui_kit::test]
fn a_missing_permission_is_on_screen_until_it_is_given(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, SMALL);
    let missing = |stage: &mut Stage| {
        let why = stage.reads("AutoPot, AutoBuff y Spammer necesitan un permiso")
            && stage.reads("no funcionarán hasta que se lo des");
        assert_eq!(why, stage.shows("check-input"));
        assert_eq!(why, stage.shows("copy-input-commands"));
        why
    };
    stage.load(&["a"], no_permission());
    assert!(missing(&mut stage), "before the server is checked");

    let status = playable(no_permission());
    stage.script.checks.take("a").send(Ok(status));
    stage.script.tools.take("a").send(Ok(tools()));
    assert!(missing(&mut stage), "with everything else ready");
    stage.click("buffs");
    let tab = stage.look(|window, _| window.find("buffs").checked());
    assert_eq!(tab, Some(true));
    assert!(missing(&mut stage), "in the other tab");

    stage.click("check-input");
    stage.script.input.take("input").send(Ok(no_permission()));
    assert!(missing(&mut stage), "it is still missing");

    stage.playing(&[client("1", "a")], &[]);
    assert!(missing(&mut stage), "while playing");

    stage.click("check-input");
    let granted = Ok(InputAccess::GRANTED);
    stage.script.input.take("input").send(granted);
    assert!(!missing(&mut stage), "it was given");
}

/// The player aims at it: it has to be in the same place whatever the server is going through.
fn play_stays_where_it_is(cx: &mut TestAppContext, size: Size<Pixels>) {
    const NAME: &str = "Un servidor con un nombre tan largo que no cabe entero en la ventana chica";
    let mut stage = Stage::open(cx, size);
    stage.load(&[NAME], InputAccess::GRANTED);
    let header = ["play", "server-menu", "edit-server"];
    // The tabs are the first thing below the card.
    let page = ["play", "server-menu", "edit-server", "combat"];
    let start = stage.places(page);
    assert_eq!(stage.label("play"), "Comprobando...");

    let status = playable(InputAccess::GRANTED);
    stage.script.checks.take(NAME).send(Ok(status));
    assert_eq!(stage.label("play"), "Jugar");
    assert_eq!(stage.places(page), start, "looking for the tools");
    stage.script.tools.take(NAME).send(Ok(tools()));
    assert!(stage.shows("open-setup") && stage.shows("open-patcher"));
    assert_eq!(stage.places(page), start, "ready");

    stage.click("play");
    assert_eq!(stage.label("play"), "Preparando...");
    assert_eq!(stage.places(page), start, "getting ready to play");
    let answer = Ok(Preparation::Prepared);
    stage.script.preparations.take(NAME).send(answer);
    stage.cx.run_until_parked();

    // A new check found that something is missing.
    assert_eq!(stage.places(page), start, "checking what was built");
    stage.script.checks.take(NAME).send(Ok(unprepared()));
    assert_eq!(stage.label("play"), "Preparar");
    assert_eq!(stage.places(page), start, "unprepared");
    stage.click("play");
    stage.launcher(|launcher, cx| {
        launcher.progress = Some(progress());
        cx.notify();
    });
    assert!(stage.shows("preparation"));
    assert_eq!(stage.places(page), start, "building");
    let answer = Ok(Preparation::Prepared);
    stage.script.preparations.take(NAME).send(answer);
    stage.cx.run_until_parked();

    assert_eq!(stage.places(page), start, "checking again");
    stage.script.checks.take(NAME).send(Ok(blocked()));
    assert_eq!(stage.label("play"), "Volver a comprobar");
    assert_eq!(stage.places(header), start[..3], "blocked");
    stage.click("play");
    assert_eq!(stage.places(header), start[..3], "checking a blocked one");
    let failed = Err("No responde".into());
    stage.script.checks.take(NAME).send(failed);
    assert_eq!(stage.places(header), start[..3], "the check failed");
    stage.click("play");
    assert_eq!(stage.places(header), start[..3], "checking a failed one");
    let status = playable(InputAccess::GRANTED);
    stage.script.checks.take(NAME).send(Ok(status));
    assert_eq!(stage.label("play"), "Jugar");
    assert_eq!(stage.places(page), start, "ready again");

    stage.launcher(|launcher, cx| {
        launcher.activity = Activity::Launching;
        cx.notify();
    });
    assert_eq!(stage.label("play"), "Iniciando...");
    assert_eq!(stage.places(page), start, "starting");

    stage.playing(&[client("1", NAME)], &[]);
    assert_eq!(stage.label("play"), "Abrir otro cliente");
    assert!(stage.shows("stop-1"));
    assert_eq!(stage.places(page), start, "one client");

    stage.playing(&[client("1", NAME), client("2", NAME)], &[]);
    assert!(stage.shows("stop-2"));
    assert_eq!(stage.places(header), start[..3], "two clients");
}

#[gpui_kit::test]
fn play_stays_where_it_is_in_a_wide_window(cx: &mut TestAppContext) {
    play_stays_where_it_is(cx, WIDE);
}

#[gpui_kit::test]
fn play_stays_where_it_is_in_a_small_window(cx: &mut TestAppContext) {
    play_stays_where_it_is(cx, SMALL);
}

#[gpui_kit::test]
fn nothing_moves_when_the_servers_are_read(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, WIDE);
    let shapes = stage.places([
        "loading-row",
        "loading-card",
        "loading-play",
        "loading-tabs",
        "loading-autopot",
        "loading-spammer",
    ]);
    stage.load(&["a"], InputAccess::GRANTED);
    let real = stage.places([
        "server-a",
        "server-card",
        "play",
        "combat-tabs",
        "autopot",
        "spammer",
    ]);
    assert_eq!(real, shapes);
    assert!(!stage.shows("loading-card"));
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    stage.script.tools.take("a").send(Ok(tools()));
}

#[gpui_kit::test]
fn another_server_starts_without_what_was_open_or_typed(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, WIDE);
    let servers = ["a", "b"].map(|name| {
        let mut server = server(name);
        server.launch.game_args = vec!["${clave}".into()];
        server.autopot.hp_percent = 50;
        server
    });
    stage.load_servers(servers.into(), InputAccess::GRANTED);
    let warned = || DependencyStatus {
        ready_to_launch: true,
        ..blocked()
    };
    stage.check("a", Ok(warned()));
    stage.check("b", Ok(warned()));

    stage.click("environment-details");
    assert!(stage.shows("copy-packages"));
    stage.click("play");
    stage.fill("clave", "secreto de a");

    // Not only a click changes it: an installation that ends brings its server up.
    stage.launcher(|launcher, cx| launcher.select("b".into(), cx));
    stage.check("b", Ok(warned()));
    assert!(!stage.shows("copy-packages"), "the details of the other");
    assert!(!stage.asks("clave"), "typed for the other");
    // The same name is asked here, and what was typed there does not answer it.
    stage.click("play");
    assert!(stage.asks("clave"));
    stage.click("play");
    assert!(stage.script.preparations.waiting().is_empty());

    stage.fill("clave", "secreto de b");
    stage.click("play");
    stage
        .script
        .preparations
        .take("b")
        .send(Ok(Preparation::Ready));
    stage.open_game("b secreto de b", client("1", "b"));
    assert!(!stage.asks("clave"), "typed for one launch");
    stage.script.tools.take("a").send(Ok(tools()));
    stage.script.tools.take("b").send(Ok(tools()));
}

/// A half-typed value belongs to the server it was typed for, even if nobody clicked away.
#[gpui_kit::test]
fn a_value_still_being_typed_stays_with_its_server(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    let percents = |stage: &mut Stage| {
        let percent = |server: &ServerConfig| server.autopot.hp_percent;
        stage.launcher(|launcher, _| launcher.servers.iter().map(percent).collect::<Vec<_>>())
    };
    let before = percents(&mut stage)[1];
    for (name, other, typed, expected) in
        [("a", "b", "77", [77, before]), ("b", "a", "66", [77, 66])]
    {
        assert_ne!(expected[0], before);
        stage.fill("% de HP", typed);
        stage.launcher(|launcher, cx| launcher.select(other.into(), cx));
        stage.check(other, Ok(playable(InputAccess::GRANTED)));
        stage.script.tools.take(other).send(Ok(tools()));
        assert_eq!(percents(&mut stage), expected, "typed for {name}");
        let saved = format!("{name} HP {typed}");
        stage.script.saves.take(&saved).send(Ok(None));
    }
}

#[gpui_kit::test]
fn leaving_a_server_that_is_being_prepared_cancels_its_launch(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.click("play");
    stage.launcher(|launcher, cx| {
        launcher.progress = Some(progress());
        cx.notify();
    });
    assert!(stage.shows("preparation"));

    stage.click("server-b");
    stage.check("b", Ok(playable(InputAccess::GRANTED)));
    assert!(!stage.shows("preparation"), "it belongs to the other");
    assert_eq!(stage.label("play"), "Jugar");
    assert!(stage.disabled("play"), "one thing at a time");

    // A launch would be a question nobody answers, and the test would end badly.
    let answer = Ok(Preparation::Ready);
    stage.script.preparations.take("a").send(answer);
    stage.cx.run_until_parked();
    stage.check("b", Ok(playable(InputAccess::GRANTED)));
    assert_eq!(stage.label("play"), "Jugar");
    assert!(!stage.disabled("play"));
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    stage.script.tools.take("b").send(Ok(tools()));
}

#[gpui_kit::test]
fn coming_back_does_not_bring_a_cancelled_launch_back(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.click("play");
    stage.click("server-b");
    stage.click("server-a");
    let answer = Ok(Preparation::Ready);
    stage.script.preparations.take("a").send(answer);
    stage.cx.run_until_parked();
    assert_eq!(stage.script.launches.waiting(), [""; 0]);

    // One check for each time a server came up and one after preparing.
    stage.check("b", Ok(playable(InputAccess::GRANTED)));
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    assert_eq!(stage.label("play"), "Jugar");
    stage.script.tools.take("b").send(Ok(tools()));
    stage.script.tools.take("a").send(Ok(tools()));
}

/// Only a game that was already open has to be opened again.
#[gpui_kit::test]
fn a_permission_given_before_playing_is_not_news_while_playing(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, WIDE);
    stage.load(&["a"], no_permission());
    stage.check("a", Ok(playable(no_permission())));
    stage.script.tools.take("a").send(Ok(tools()));
    // It is given while the game is on its way.
    stage.click("play");
    stage.click("check-input");
    let granted = || Ok(InputAccess::GRANTED);
    stage.script.input.take("input").send(granted());
    assert!(stage.reads("funcionarán al abrir el juego"));

    let answer = Ok(Preparation::Ready);
    stage.script.preparations.take("a").send(answer);
    stage.open_game("a", client("1", "a"));
    assert!(!stage.reads("Permiso listo"));

    stage.launcher(|launcher, cx| {
        launcher.input = no_permission();
        cx.notify();
    });
    stage.click("check-input");
    stage.script.input.take("input").send(granted());
    assert!(stage.reads("Cierra el juego y ábrelo otra vez"));
}

#[gpui_kit::test]
fn a_late_answer_does_not_replace_a_newer_one(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.click("server-b");
    let b = stage.script.checks.take("b");
    stage.click("server-a");
    let first = stage.script.checks.take("a");
    stage.launcher(|launcher, cx| launcher.check_environment(cx));
    let tools_b = stage.script.tools.take("b");
    let tools_a = stage.script.tools.take("a");

    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    tools_a.send(Ok(tools()));
    assert_eq!(stage.label("play"), "Jugar");
    assert!(stage.shows("open-setup"));

    first.send(Ok(blocked()));
    b.send(Err("Tarde".into()));
    let mut without = tools();
    without.open_setup.found = false;
    tools_b.send(Ok(without));
    assert_eq!(stage.label("play"), "Jugar");
    assert!(stage.shows("open-setup"));
}

#[gpui_kit::test]
fn two_clients_leave_the_combat_tools_out(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, WIDE);
    let mut server = server("a");
    server.spammer.keys = vec!["F1".into()];
    server.autobuff.rules = vec![AutobuffRule {
        id: "rule".into(),
        label: "Poción".into(),
        status_id: 37,
        key: "F2".into(),
        cooldown_ms: 1000,
        priority: 0,
        enabled: true,
    }];
    stage.load_servers(vec![server], InputAccess::GRANTED);
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    stage.script.tools.take("a").send(Ok(tools()));
    let usable = |stage: &mut Stage| {
        [
            ("combat", CombatTool::Autopot),
            ("combat", CombatTool::Spammer),
            ("buffs", CombatTool::Autobuff),
        ]
        .map(|(tab, tool)| {
            stage.click(tab);
            !stage.disabled(("tool", tool as usize))
        })
    };
    stage.playing(&[client("1", "a")], &[]);
    assert_eq!(usable(&mut stage), [true; 3]);

    stage.playing(&[client("1", "a"), client("2", "a")], &[]);
    assert_eq!(
        usable(&mut stage),
        [false; 3],
        "which one would they act on?"
    );
    assert!(stage.shows("stop-1"));
    assert!(stage.shows("stop-2"));

    stage.playing(&[client("2", "a")], &[]);
    assert_eq!(usable(&mut stage), [true; 3]);
    assert!(!stage.shows("stop-1"));
    assert!(stage.shows("stop-2"));
}

/// Pressing "Comprobar de nuevo" while the server was still being checked brought the notice back.
#[gpui_kit::test]
fn a_late_check_does_not_take_a_permission_back(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, WIDE);
    stage.load(&["a"], no_permission());
    stage.click("check-input");
    let granted = Ok(InputAccess::GRANTED);
    stage.script.input.take("input").send(granted);
    assert!(stage.reads("Permiso listo"));

    stage.check("a", Ok(playable(no_permission())));
    assert!(stage.reads("Permiso listo"));
    assert!(!stage.shows("check-input"));

    // Asked for later, it does count.
    stage.launcher(|launcher, cx| launcher.check_environment(cx));
    stage.check("a", Ok(playable(no_permission())));
    assert!(stage.shows("check-input"));
    stage.script.tools.take("a").send(Ok(tools()));
}

#[gpui_kit::test]
fn only_the_last_check_of_the_permissions_speaks(cx: &mut TestAppContext) {
    for late in [Ok(no_permission()), Err("Tarde".to_string())] {
        for late_first in [false, true] {
            let mut stage = Stage::open(cx, WIDE);
            stage.load(&["a", "b"], no_permission());
            stage.check("a", Ok(playable(no_permission())));
            stage.click("check-input");
            let earlier = stage.script.input.take("input");
            stage.click("server-b");
            stage.check("b", Ok(playable(no_permission())));
            stage.check("b", Ok(playable(no_permission())));
            stage.click("check-input");
            let last = stage.script.input.take("input");

            let granted = Ok(InputAccess::GRANTED);
            if late_first {
                earlier.send(late.clone());
                assert!(stage.disabled("check-input"), "the last one is on its way");
                last.send(granted);
            } else {
                last.send(granted);
                assert!(stage.reads("Permiso listo"));
                earlier.send(late.clone());
            }
            assert!(stage.reads("Permiso listo"));
            assert!(!stage.shows("dismiss-error"));
            stage.script.tools.take("a").send(Ok(tools()));
            stage.script.tools.take("b").send(Ok(tools()));
        }
    }
}

/// The player asked and has to be told, even if a check of the server found out first.
#[gpui_kit::test]
fn a_check_that_was_asked_for_always_answers(cx: &mut TestAppContext) {
    for server_asked_later in [false, true] {
        let mut stage = Stage::open(cx, WIDE);
        stage.load(&["a"], no_permission());
        if server_asked_later {
            stage.check("a", Ok(playable(no_permission())));
        }
        stage.click("check-input");
        if server_asked_later {
            stage.launcher(|launcher, cx| launcher.check_environment(cx));
        }
        stage.check("a", Ok(playable(InputAccess::GRANTED)));
        assert!(!stage.shows("check-input"));
        let granted = Ok(InputAccess::GRANTED);
        stage.script.input.take("input").send(granted);
        assert!(stage.reads("Permiso listo"));
        stage.script.tools.take("a").send(Ok(tools()));
    }
}

#[gpui_kit::test]
fn a_permission_asked_before_the_game_opened_does_not_close_it(cx: &mut TestAppContext) {
    for answered_first in [true, false] {
        let mut stage = Stage::open(cx, WIDE);
        stage.load(&["a"], no_permission());
        stage.check("a", Ok(playable(no_permission())));
        stage.script.tools.take("a").send(Ok(tools()));
        stage.click("play");
        stage.click("check-input");
        let answer = Ok(Preparation::Ready);
        stage.script.preparations.take("a").send(answer);
        stage.cx.run_until_parked();

        let permission = stage.script.input.take("input");
        let granted = Ok(InputAccess::GRANTED);
        if answered_first {
            permission.send(granted);
            stage.open_game("a", client("1", "a"));
        } else {
            stage.open_game("a", client("1", "a"));
            permission.send(granted);
        }
        assert!(!stage.reads("Permiso listo"));
        assert!(!stage.shows("check-input"));
    }
}

#[gpui_kit::test]
fn a_game_that_closed_while_another_opened_does_not_stay(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.playing(&[client("1", "a")], &[]);
    stage.click("play");
    let answer = Ok(Preparation::Ready);
    stage.script.preparations.take("a").send(answer);
    stage.cx.run_until_parked();

    // The first one closes, and the launch had looked before that.
    stage.launcher(|launcher, cx| launcher.refresh_clients(cx));
    let after = || Ok((vec![client("2", "a")], Vec::new()));
    stage.script.censuses.take("clients").send(after());
    let before = Ok((vec![client("1", "a"), client("2", "a")], Vec::new()));
    let answer = Ok((Ok(client("2", "a")), before));
    stage.script.launches.take("a").send(answer);
    stage.cx.run_until_parked();
    stage.script.censuses.take("clients").send(after());
    assert!(!stage.shows("stop-1"));
    assert!(stage.shows("stop-2"));
}

/// Presses the window's close button. Says whether it closed at once.
fn close(stage: &mut Stage) -> bool {
    let closed = VisualTestContext::from_window(stage.window, stage.cx).simulate_close();
    stage.cx.run_until_parked();
    closed
}

fn answer(stage: &mut Stage, button: usize) {
    stage.look(|window, cx| window.click(button, cx));
    stage.cx.run_until_parked();
}

fn is_open(stage: &mut Stage) -> bool {
    stage.cx.windows().contains(&stage.window)
}

const CLOSE: usize = 0;
const CANCEL: usize = 1;

/// It used to take the games with it without a word.
#[gpui_kit::test]
fn closing_asks_before_taking_the_games_with_it(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    assert!(close(&mut stage), "nothing would be lost");

    stage.playing(&[client("1", "a"), client("2", "b")], &[]);
    assert!(!close(&mut stage));
    assert!(stage.asks("Cancelar"));
    assert!(!close(&mut stage), "one question is enough");
    answer(&mut stage, CANCEL);
    assert!(is_open(&mut stage));
    assert!(!stage.asks("Cancelar"));

    assert!(!close(&mut stage));
    answer(&mut stage, CLOSE);
    assert!(!is_open(&mut stage));
}

#[gpui_kit::test]
fn a_change_that_was_not_saved_says_so_until_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    let change = |stage: &mut Stage, percent| {
        stage.launcher(|launcher, cx| {
            launcher.edit_server("a", |server| server.autopot.hp_percent = percent, cx);
        });
        stage.script.saves.take(&format!("a HP {percent}"))
    };
    let full = || Err("El disco está lleno".to_string());
    let clients = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        let census = Ok((Vec::new(), Vec::new()));
        stage.script.censuses.take("clients").send(census);
    };

    let early = change(&mut stage, 41);
    change(&mut stage, 42).send(Ok(None));
    early.send(full());
    assert!(!stage.shows("save-again"), "the later one wrote both");

    change(&mut stage, 43).send(full());
    assert!(stage.reads("Cambios sin guardar"));
    stage.click("save-again");
    stage.script.saves.take("again").send(full());
    clients(&mut stage);
    assert!(stage.shows("save-again"));

    // Nothing that could delete a game starts while a server may be only on screen.
    stage.click("play");
    assert_eq!(stage.script.preparations.waiting(), [""; 0]);
    assert!(stage.reads("Guárdalos antes de continuar"));

    // Closing tries once more, and only leaves the changes behind if the player says so.
    assert!(!close(&mut stage));
    stage.script.saves.take("again").send(full());
    stage.cx.run_until_parked();
    assert!(stage.asks("Cerrar sin guardar"));
    answer(&mut stage, CANCEL);
    assert!(is_open(&mut stage) && stage.shows("save-again"));

    stage.click("save-again");
    stage.script.saves.take("again").send(Ok(None));
    clients(&mut stage);
    assert!(!stage.shows("save-again"));

    // Still on its way to the disk: it closes as soon as it gets there.
    let last = change(&mut stage, 44);
    assert!(!close(&mut stage));
    stage.script.saves.take("again").send(Ok(None));
    stage.cx.run_until_parked();
    assert!(!is_open(&mut stage));
    last.send(Ok(None));
}

/// The window is drawn next to a game: once for each piece of news, once for many that come
/// together, and never when nothing happens.
#[gpui_kit::test]
fn playing_draws_the_window_only_for_news(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    let (outbox, inbox) = pair();
    stage.launcher(|launcher, cx| launcher.listen(inbox, cx));
    stage.playing(&[client("1", "a")], &[CombatTool::Autopot]);
    let life = |cur_hp| {
        AppEvent::AutopotStatus(AutopotStatusEvent {
            active: true,
            cur_hp,
            max_hp: 1000,
            ..Default::default()
        })
    };
    let line = |n: u32| {
        AppEvent::ToolLog(LogEvent {
            line: format!("Línea {n}"),
        })
    };
    outbox.post(life(1000));
    stage.cx.run_until_parked();

    DRAWN.set(0);
    for hp in 0..100 {
        outbox.post(life(hp));
        stage.cx.run_until_parked();
    }
    assert_eq!(DRAWN.take(), 100, "one by one");

    for n in 100..200 {
        outbox.post(life(n));
        outbox.post(line(n));
    }
    stage.cx.run_until_parked();
    assert_eq!(DRAWN.take(), 1, "together");
    let shown = stage.launcher(|launcher, _| (launcher.combat.autopot.cur_hp, launcher.logs.len()));
    assert_eq!(shown, (199, 100));

    DRAWN.set(0);
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    assert_eq!(DRAWN.take(), 0, "in peace");
}

#[gpui_kit::test]
fn an_installation_reports_beside_a_preparation(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    let (outbox, inbox) = pair();
    stage.launcher(|launcher, cx| launcher.listen(inbox, cx));
    outbox.post(AppEvent::Progress(ProgressEvent {
        operation_id: Some("other".into()),
        ..progress()
    }));
    stage.cx.run_until_parked();
    let (installing, preparing) = stage.launcher(|launcher, _| {
        let percent = |id| Some(launcher.installation_progress(id)?.percent);
        (
            (percent("other"), percent("another")),
            launcher.progress.is_some(),
        )
    });
    assert_eq!(installing, (Some(40), None));
    assert!(!preparing);
}

fn stored(path: &str, owner: Option<&str>, usage: EnvironmentUse) -> StoredEnvironment {
    StoredEnvironment {
        path: path.into(),
        owner: owner.map(Into::into),
        runner: Some("Wine 7.16".into()),
        usage,
        holds_game: false,
        modified: None,
    }
}

fn takes(bytes: u64) -> Result<Option<DiskSize>, String> {
    Ok(Some(DiskSize {
        bytes,
        added: bytes,
        complete: true,
    }))
}

/// Sizes arrive one by one, long after the list. None of them moves what is already there.
#[gpui_kit::test]
fn storage_fills_in_without_moving(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.click("settings");
    assert!(stage.reads("Buscando entornos"));
    let list = vec![
        stored("/one", Some("Honey"), EnvironmentUse::Previous),
        stored("/two", None, EnvironmentUse::Orphan),
    ];
    stage.script.environments.take("/runner").send(Ok(list));
    assert!(stage.reads("Honey") && stage.reads("Anterior"));
    assert!(stage.reads("Servidor quitado") && stage.reads("Sin servidor"));
    assert!(stage.reads("Midiendo...") && stage.disabled("refresh-storage"));
    let places = |stage: &mut Stage| {
        stage
            .look(|window, _| [0, 1usize].map(|index| window.find(("environment", index)).bounds()))
    };
    let before = places(&mut stage);

    stage.script.sizes.take("/one").send(takes(1_400_000_000));
    assert!(stage.reads("1,4 GB") && !stage.reads("en 2 entornos"));
    // Only one is measured at a time.
    assert_eq!(stage.script.sizes.waiting(), ["/two"]);
    let partial = DiskSize {
        bytes: 600_000_000,
        added: 600_000_000,
        complete: false,
    };
    stage.script.sizes.take("/two").send(Ok(Some(partial)));
    assert!(stage.reads("Al menos 600 MB") && stage.reads("Al menos 2,0 GB en 2 entornos"));
    assert_eq!(places(&mut stage), before);

    // Looking again keeps the list where it is while there is no other.
    stage.click("refresh-storage");
    assert!(stage.reads("Midiendo...") && !stage.reads("1,4 GB"));
    assert_eq!(places(&mut stage), before);
    stage
        .script
        .environments
        .take("/runner")
        .send(Ok(Vec::new()));
    assert!(stage.reads("Todavía no hay entornos") && !stage.reads("Honey"));
}

/// What tells one environment from another is read without the mouse, and the rest opens with the
/// keyboard. It fits in the smallest window.
#[gpui_kit::test]
fn storage_explains_each_environment(cx: &mut TestAppContext) {
    let mut stage = Stage::open(cx, SMALL);
    stage.load(&["a"], InputAccess::GRANTED);
    stage.check("a", Ok(playable(InputAccess::GRANTED)));
    stage.script.tools.take("a").send(Ok(tools()));
    stage.click("settings");
    let reason = "no tiene manifiesto del launcher";
    let list = vec![
        StoredEnvironment {
            holds_game: true,
            ..stored("/data/one", Some("Honey"), EnvironmentUse::Previous)
        },
        stored("/data/aaaa-v3-0123456789", None, EnvironmentUse::Orphan),
        stored("/data/bbbb-v3-0123456789", None, EnvironmentUse::Orphan),
        stored(
            "/data/four",
            None,
            EnvironmentUse::Unverified(reason.into()),
        ),
    ];
    let folders: Vec<_> = list.iter().map(|one| one.path.clone()).collect();
    stage.script.environments.take("/runner").send(Ok(list));
    for folder in &folders {
        stage.cx.run_until_parked();
        stage.script.sizes.take(folder).send(takes(500_000));
    }
    stage.look(|window, _| {
        let row = window.find(("environment", 3usize)).bounds();
        assert!(row.right() <= window.viewport_size().width);
        let more = window.find(("environment-more", 0usize));
        assert_eq!(more.label(), Some("Detalles de Honey · Wine 7.16"));
    });
    let said: Vec<String> = stage.look(|window, _| {
        let all = texts(window);
        all.iter().map(|one| one.text().to_string()).collect()
    });
    for words in [
        "Honey",
        " · Wine 7.16",
        "Anterior · Ahora usas otro entorno para este servidor.",
        "Protegido para conservar datos del juego.",
        " · Wine 7.16 (aaaa…6789)",
        " · Wine 7.16 (bbbb…6789)",
    ] {
        assert!(said.iter().any(|one| one == words), "{words}: {said:?}");
    }
    assert!(!said.iter().any(|one| one.contains(reason)));

    // After the refresh button come the details of each row, in order.
    stage.click("refresh-storage");
    let again = stored(
        "/data/four",
        None,
        EnvironmentUse::Unverified(reason.into()),
    );
    stage
        .script
        .environments
        .take("/runner")
        .send(Ok(vec![again]));
    stage.cx.run_until_parked();
    stage.script.sizes.take("/data/four").send(takes(500_000));
    let has = |stage: &mut Stage, words: &str| {
        stage.look(|window, _| texts(window).iter().any(|one| one.text().contains(words)))
    };
    let mut opened = false;
    for _ in 0..30 {
        stage.look(|window, cx| window.press("tab", cx));
        let here = stage
            .look(|window, _| window.find(("environment-more", 0usize)).focused() == Some(true));
        if here {
            stage.look(|window, cx| window.press("enter", cx));
            opened = true;
            break;
        }
    }
    assert!(opened, "the keyboard never reaches the details");
    assert!(has(&mut stage, reason) && has(&mut stage, "Carpeta: /data/four"));
    stage.look(|window, cx| window.press("enter", cx));
    assert!(!has(&mut stage, reason));
}

/// Leaving stops the measuring, and what was already on its way does not reach the next visit.
#[gpui_kit::test]
fn storage_forgets_an_answer_nobody_waits_for(cx: &mut TestAppContext) {
    let mut stage = Stage::ready(cx);
    stage.click("settings");
    let old = stage.script.environments.take("/runner");
    // Asked for again before the first answer.
    stage.click("settings");
    let new = stage.script.environments.take("/runner");
    let one = |owner| vec![stored("/one", Some(owner), EnvironmentUse::Current)];
    new.send(Ok(one("Nuevo")));
    old.send(Ok(one("Viejo")));
    assert!(stage.reads("Nuevo") && !stage.reads("Viejo"));
    assert_eq!(stage.script.sizes.waiting(), ["/one"]);

    stage.launcher(|launcher, _| launcher.storage = None);
    stage.script.sizes.take("/one").send(Ok(None));
    stage.cx.run_until_parked();
    assert!(stage.launcher(|launcher, _| launcher.storage.is_none()));

    stage.click("settings");
    let failed = Err("No se pudieron leer los entornos".to_string());
    stage.script.environments.take("/runner").send(failed);
    assert!(stage.reads("No se pudieron leer los entornos"));
    assert!(!stage.disabled("refresh-storage"));
}
