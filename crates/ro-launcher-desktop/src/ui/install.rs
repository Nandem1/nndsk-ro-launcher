//! Running a game's installer and telling the launcher which program it left behind.

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Disableable, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::installation::{
    CreateInstallation, InstallationDraft, InstallationStatus,
};

use super::controls::{browse, picker};
use super::{caption, field, name_from, panel, runner_name};
use crate::installations::Installations;
use crate::launcher::Launcher;
use crate::theme::*;

pub struct InstallView {
    launcher: Entity<Launcher>,
    installations: Entity<Installations>,
    /// `None` until the player opens the installer for the first time.
    id: Option<String>,
    name: Entity<InputState>,
    installer: Entity<InputState>,
    runner: String,
    /// Folder outside the environment, offered to the installer as drive R.
    destination: Option<String>,
    webview2: bool,
    executable: Entity<InputState>,
    patcher: Entity<InputState>,
    candidates: Option<Vec<String>>,
    busy: bool,
    error: Option<String>,
}

impl EventEmitter<DismissEvent> for InstallView {}

#[derive(Clone, Copy)]
enum Pick {
    Installer,
    Destination,
    Executable,
    Patcher,
}

/// How an installation is going, in a few words.
pub(super) fn describe(draft: &InstallationDraft, launcher: &Launcher) -> String {
    let text = status_text(draft.status);
    match launcher.installation_progress(&draft.id) {
        Some(progress) if draft.status == InstallationStatus::Preparing => {
            format!("{text} · {}%", progress.percent)
        }
        _ => text.into(),
    }
}

fn status_text(status: InstallationStatus) -> &'static str {
    match status {
        InstallationStatus::Pending => "Lista para instalar",
        InstallationStatus::Preparing => "Preparando el entorno",
        InstallationStatus::Running => "Instalador abierto",
        InstallationStatus::Stopping => "Deteniendo la instalación",
        InstallationStatus::AwaitingClient => "Falta elegir el juego instalado",
        InstallationStatus::Failed => "La instalación necesita atención",
        InstallationStatus::Interrupted => "Instalación interrumpida",
        InstallationStatus::Completed => "Servidor agregado",
    }
}

impl InstallView {
    pub fn new(
        launcher: Entity<Launcher>,
        installations: Entity<Installations>,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&installations, |_, _, cx| cx.notify()).detach();
        let mut input =
            |hint: &'static str| cx.new(|cx| InputState::new(window, cx).placeholder(hint));
        let (name, installer) = (input("Mi servidor"), input("/ruta/al/Instalador.exe"));
        let (executable, patcher) = (input("Ejecutable del juego"), input("Opcional"));
        let state = launcher.read(cx);
        let default = state.settings.as_ref().map(|all| &all.default_runner);
        let runner = state
            .runners
            .iter()
            .find(|runner| Some(&runner.path) == default)
            .or(state.runners.first())
            .map(|runner| runner.path.clone())
            .unwrap_or_default();
        Self {
            launcher,
            installations,
            id,
            name,
            installer,
            runner,
            destination: None,
            webview2: false,
            executable,
            patcher,
            candidates: None,
            busy: false,
            error: None,
        }
    }

    fn pick(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let folder = matches!(pick, Pick::Destination);
        browse(
            folder,
            window,
            cx,
            move |this: &mut Self, chosen, window, cx| {
                match chosen {
                    Ok(path) => this.picked(pick, path, window, cx),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            },
        );
    }

    fn picked(&mut self, pick: Pick, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        let text = path.to_string_lossy().into_owned();
        let input = match pick {
            Pick::Destination => {
                self.destination = Some(text);
                return;
            }
            Pick::Installer => {
                if self.name.read(cx).value().trim().is_empty() {
                    let name = name_from(&path);
                    self.name
                        .update(cx, |input, cx| input.set_value(name, window, cx));
                }
                &self.installer
            }
            Pick::Executable => &self.executable,
            Pick::Patcher => &self.patcher,
        };
        input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// Shows the outcome of a backend change; `done` only runs if it worked.
    fn wait<T: 'static>(
        &mut self,
        task: Task<Result<T, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match result {
                    Ok(value) => done(this, value, window, cx),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn create(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let input = CreateInstallation {
            name: self.name.read(cx).value().trim().to_string(),
            installer_path: self.installer.read(cx).value().trim().to_string(),
            destination_path: self.destination.clone(),
            runner: self.runner.clone(),
            require_webview2: self.webview2,
        };
        let task = self.installations.update(cx, |installations, cx| {
            installations.ask(move |app, _| api::create_installation(app, input), cx)
        });
        // The entry exists from here on, so a failed start can be retried without a second one.
        self.wait(task, window, cx, |this, draft, window, cx| {
            this.id = Some(draft.id);
            this.start(window, cx);
        });
    }

    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        let task = self.installations.update(cx, |installations, cx| {
            installations.ask(move |app, host| api::start_installation(host, app, id), cx)
        });
        self.wait(task, window, cx, |this, _, window, cx| {
            // What was chosen before says nothing about what this run will leave.
            this.candidates = None;
            for input in [&this.executable, &this.patcher] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        });
    }

    fn stop(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        let task = self.installations.update(cx, |installations, cx| {
            installations.ask(move |app, _| api::cancel_installation(app, id), cx)
        });
        self.wait(task, window, cx, |_, _, _, _| {});
    }

    fn find(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.id.clone() else { return };
        let task = self.installations.update(cx, |installations, cx| {
            installations.ask(move |app, _| api::scan_installation_candidates(app, id), cx)
        });
        self.wait(task, window, cx, |this, found, _, _| {
            this.candidates = Some(found);
        });
    }

    fn finish(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.id.as_deref();
        let Some(draft) = id.and_then(|id| self.installations.read(cx).get(id).cloned()) else {
            return;
        };
        let executable = self.executable.read(cx).value().trim().to_string();
        let patcher = Some(self.patcher.read(cx).value().trim().to_string());
        let patcher = patcher.filter(|path| !path.is_empty());
        let answer = self.launcher.update(cx, |launcher, cx| {
            launcher.finish_installation(draft, executable, patcher, cx)
        });
        let task = cx.spawn(async move |_, _| {
            answer
                .await
                .unwrap_or_else(|_| Err("La ventana se está cerrando".into()))
        });
        self.wait(task, window, cx, |this, (), _, cx| {
            this.installations
                .update(cx, |installations, cx| installations.refresh(cx));
            cx.emit(DismissEvent);
        });
    }

    fn path(
        &self,
        id: &'static str,
        label: &'static str,
        input: &Entity<InputState>,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> Div {
        field(label).child(
            h_flex()
                .gap_2()
                .child(Input::new(input).disabled(self.busy).aria_label(label))
                .child(
                    Button::new(id)
                        .label("Buscar...")
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.pick(pick, window, cx)),
                        ),
                ),
        )
    }

    fn render_new(&self, cx: &mut Context<Self>) -> Div {
        let launcher = self.launcher.read(cx);
        let runners = launcher
            .runners
            .iter()
            .map(|runner| (runner.name.clone().into(), runner.path.clone()))
            .collect();
        let current = runner_name(launcher, &self.runner);
        let this = cx.weak_entity();
        v_flex()
            .gap_3()
            .child(self.path(
                "pick-installer",
                "Instalador",
                &self.installer,
                Pick::Installer,
                cx,
            ))
            .child(field("Nombre").child(Input::new(&self.name).disabled(self.busy)))
            .child(field("Runner para este servidor").child(h_flex().child(picker(
                "install-runner",
                current,
                runners,
                self.busy,
                move |path, cx| {
                    let path = path.to_string();
                    this.update(cx, |this, cx| {
                        this.runner = path;
                        cx.notify();
                    })
                    .ok();
                },
            ))))
            .child(caption(
                "Deja la carpeta que proponga el instalador, como C:\\. Después eliges aquí el ejecutable del juego.",
            ))
            .child(
                Checkbox::new("install-webview2")
                    .label("El instalador necesita Microsoft Edge WebView2")
                    .checked(self.webview2)
                    .disabled(self.busy)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.webview2 = *on;
                        cx.notify();
                    })),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        caption(match &self.destination {
                            Some(path) => format!("Carpeta externa (unidad R:): {path}"),
                            None => "Opcional: instalar en una carpeta tuya, visible como unidad R:"
                                .into(),
                        })
                        .flex_1(),
                    )
                    .child(
                        Button::new("pick-destination")
                            .small()
                            .label("Elegir carpeta")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.pick(Pick::Destination, window, cx)
                            })),
                    )
                    .when(self.destination.is_some(), |row| {
                        row.child(
                            Button::new("clear-destination")
                                .small()
                                .ghost()
                                .label("Quitar")
                                .disabled(self.busy)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.destination = None;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                h_flex().justify_end().child(
                    Button::new("create-installation")
                        .primary()
                        .label("Preparar y abrir instalador")
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::create)),
                ),
            )
    }

    fn render_draft(&self, draft: InstallationDraft, cx: &mut Context<Self>) -> Div {
        let runner = runner_name(self.launcher.read(cx), &draft.runner);
        let active = draft.status.is_active();
        let chooses = matches!(
            draft.status,
            InstallationStatus::AwaitingClient | InstallationStatus::Completed
        );
        v_flex()
            .gap_3()
            .child(
                div()
                    .font_semibold()
                    .child(format!("{} · {}", draft.name, describe(&draft, self.launcher.read(cx)))),
            )
            .child(caption(format!("Runner: {runner}")))
            .when_some(draft.message.clone(), |page, message| {
                page.child(caption(message))
            })
            .when(active, |page| {
                page.child(caption(
                    "Puedes volver a la ventana principal; el instalador sigue abierto y lo retomas desde la lista de servidores.",
                ))
                .child(
                    h_flex().child(
                        Button::new("stop-installation")
                            .label("Detener instalación")
                            .disabled(self.busy || draft.status == InstallationStatus::Stopping)
                            .on_click(cx.listener(Self::stop)),
                    ),
                )
            })
            .when(chooses, |page| page.child(self.render_choice(cx)))
            .when(draft.status.can_restart(), |page| {
                page.child(
                    h_flex().child(
                        Button::new("restart-installation")
                            .label("Abrir el instalador de nuevo")
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.start(window, cx))),
                    ),
                )
            })
    }

    fn render_choice(&self, cx: &mut Context<Self>) -> Div {
        let candidates = self.candidates.iter().flatten().map(|path| {
            let chosen = path.clone();
            Button::new(SharedString::from(format!("candidate-{path}")))
                .small()
                .label(path.rsplit('/').next().unwrap_or(path).to_string())
                .tooltip(path.clone())
                .disabled(self.busy)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.picked(Pick::Executable, chosen.clone().into(), window, cx);
                    cx.notify();
                }))
        });
        let found_none = self.candidates.as_ref().is_some_and(Vec::is_empty);
        v_flex()
            .gap_3()
            .child(
                h_flex().child(
                    Button::new("find-candidates")
                        .label("Buscar el juego instalado")
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::find)),
                ),
            )
            .child(h_flex().gap_2().flex_wrap().children(candidates))
            .when(found_none, |page| {
                page.child(caption(
                    "No se encontró ningún juego. Abre el instalador de nuevo o elige el ejecutable a mano.",
                ))
            })
            .child(self.path(
                "pick-executable",
                "Ejecutable del juego",
                &self.executable,
                Pick::Executable,
                cx,
            ))
            .child(self.path(
                "pick-patcher",
                "Patcher",
                &self.patcher,
                Pick::Patcher,
                cx,
            ))
            .child(caption(
                "El juego usará este mismo entorno, que no se podrá rearmar porque contiene la instalación.",
            ))
            .child(
                h_flex().justify_end().child(
                    Button::new("finish-installation")
                        .primary()
                        .label("Agregar servidor")
                        .disabled(self.busy)
                        .on_click(cx.listener(Self::finish)),
                ),
            )
    }
}

impl Render for InstallView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let installations = self.installations.read(cx);
        let draft = self.id.as_deref().and_then(|id| installations.get(id));
        let draft = draft.cloned();
        let error = self.error.clone().or(installations.error.clone());
        let body = match draft {
            Some(draft) => self.render_draft(draft, cx),
            None if self.id.is_some() => v_flex().child(caption("Cargando...")),
            None => self.render_new(cx),
        };
        panel("Instalar servidor")
            .child(body)
            .when_some(error, |page, error| {
                page.child(caption(error).text_color(rgb(BAD)))
            })
            .child(
                h_flex().child(
                    Button::new("leave-installation")
                        .ghost()
                        .label("Volver")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(DismissEvent))),
                ),
            )
    }
}
