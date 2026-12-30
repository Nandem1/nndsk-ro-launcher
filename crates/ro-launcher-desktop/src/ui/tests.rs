//! The window as the player finds it: it is drawn, clicked and asked where things are. The answers
//! of the system come from a script, so nothing here reads the disk or waits for real time.

// `gpui_kit::*` brings its own `test`, which needs this one.
use core::prelude::v1::test;
use std::sync::Arc;

use gpui_kit::base::test_support::{TextSnapshot, texts};
use gpui_kit::test::TestWindowExt;
use gpui_kit::*;
use ro_launcher_app::api::{CombatTool, Preparation};
use ro_launcher_app::models::dependency::{
    DependencyStatus, InputAccess, InputStep, RuntimeCheckSeverity,
};
use ro_launcher_app::models::environment::{
    EnvironmentAssessment, EnvironmentDomain, EnvironmentIntent, EnvironmentIssue, LaunchReadiness,
    ToolProvider,
};
use ro_launcher_app::models::game_client::{GameClientSnapshot, GameClientStatus};
use ro_launcher_app::models::progress::ProgressEvent;
use ro_launcher_app::models::runner::RunnerInfo;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::{
    ClientDiagnostics, DgVoodooStatus, ServerToolsStatus, ToolInfo,
};
use ro_launcher_app::models::settings::AppSettings;

use super::Shell;
use crate::backend::Backend;
use crate::installations::Installations;
use crate::launcher::{Activity, Launcher, Loaded};
use crate::script::Script;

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
        let loaded = Loaded {
            servers: servers.iter().map(|name| server(name)).collect(),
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

    fn launcher<R>(&mut self, act: impl FnOnce(&mut Launcher, &mut Context<Launcher>) -> R) -> R {
        self.launcher.update(self.cx, act)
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

    fn places<const N: usize>(&mut self, ids: [&'static str; N]) -> [Bounds<Pixels>; N] {
        self.look(|window, _| ids.map(|id| window.find(id).bounds()))
    }
}

/// Something was asked and the test never noticed.
impl Drop for Stage<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let script = &self.script;
            assert_eq!(script.input.waiting(), [""; 0]);
            assert_eq!(script.checks.waiting(), [""; 0]);
            assert_eq!(script.tools.waiting(), [""; 0]);
            assert_eq!(script.preparations.waiting(), [""; 0]);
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
        memory_access: None,
        profile_memory: None,
    }
}

fn playable(input: InputAccess) -> DependencyStatus {
    DependencyStatus {
        wine: true,
        winetricks: true,
        dxvk: true,
        prefix_configured: true,
        audio_ok: true,
        audio_driver: "pulse".into(),
        audio_stack: "pipewire".into(),
        audio_warning: None,
        input,
        prefix_ok: true,
        prefix_warning: None,
        dxvk_ok: true,
        dxvk_warning: None,
        runner_kind: "wine".into(),
        runner_ok: true,
        runner_warning: None,
        prefix_path: "/prefix".into(),
        prefix_scope: "server".into(),
        prefix_managed: true,
        ready_to_launch: true,
        can_setup: true,
        can_reset: true,
        checks: Vec::new(),
        environment: None,
        runtime_plan: None,
        compatibility: None,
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
            schema_version: 1,
            provider: ToolProvider::WineHostTools,
            launch: LaunchReadiness::Blocked,
            preparation_available: false,
            rebuild_available: false,
            issues: vec![EnvironmentIssue {
                code: "runner".into(),
                domain: EnvironmentDomain::Runner,
                severity: RuntimeCheckSeverity::Error,
                affects: vec![EnvironmentIntent::Launch],
                title: "Falta el runner".into(),
                message: "No está donde estaba".into(),
                remediation: None,
            }],
            actions: Vec::new(),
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
        launcher.progress = Some(ProgressEvent {
            step: "Descargando un componente con un nombre bastante largo".into(),
            percent: 40,
            operation_id: None,
        });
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
