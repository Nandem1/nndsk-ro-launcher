//! Adding a server, or changing one that exists.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{Disableable, Sizable, h_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::launch::LaunchStrategy;
use ro_launcher_app::models::server::ServerConfig;

use super::controls::{browse, picker};
use super::{caption, field, name_from, panel, runner_name};
use crate::launcher::Launcher;
use crate::theme::*;

const DIRECT: &str = "Abrir el juego directamente";
const PATCHER: &str = "Abrir el patcher";

pub struct ServerForm {
    launcher: Entity<Launcher>,
    /// `None` while adding.
    server: Option<ServerConfig>,
    name: Entity<InputState>,
    executable: Entity<InputState>,
    patcher: Entity<InputState>,
    game_args: Entity<TextareaState>,
    patcher_args: Entity<TextareaState>,
    runner: Option<String>,
    strategy: LaunchStrategy,
    webview2: bool,
    error: Option<String>,
}

pub enum Closed {
    Done,
    /// The player has an installer, not an installed game.
    Install,
}

impl EventEmitter<Closed> for ServerForm {}

impl ServerForm {
    pub fn new(
        launcher: Entity<Launcher>,
        server: Option<ServerConfig>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let shown = server.clone().unwrap_or_else(|| ServerConfig::new("", ""));
        let mut input = |value: String, hint: &'static str| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value)
            })
        };
        let name = input(shown.name, "Mi servidor");
        let executable = input(shown.executable_path, "/ruta/al/cliente/Ragexe.exe");
        let patcher = input(shown.patcher_path.unwrap_or_default(), "Opcional");
        let mut args = |values: Vec<String>, hint: &'static str| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(3)
                    .placeholder(hint)
                    .default_value(values.join("\n"))
            })
        };
        let game_args = args(shown.launch.game_args, "-1rag1");
        let patcher_args = args(shown.launch.patcher_args, "--server=nombre");
        name.update(cx, |name, cx| name.focus(window, cx));
        Self {
            launcher,
            server,
            name,
            executable,
            patcher,
            game_args,
            patcher_args,
            runner: shown.runner,
            strategy: shown.launch.strategy,
            webview2: shown.launch.require_webview2,
            error: None,
        }
    }

    fn browse(&mut self, patcher: bool, window: &mut Window, cx: &mut Context<Self>) {
        browse(
            false,
            window,
            cx,
            move |this: &mut Self, chosen, window, cx| {
                match chosen {
                    Ok(path) => {
                        let input = if patcher {
                            &this.patcher
                        } else {
                            &this.executable
                        };
                        let text = path.to_string_lossy().into_owned();
                        input.update(cx, |input, cx| input.set_value(text, window, cx));
                        if !patcher && this.name.read(cx).value().trim().is_empty() {
                            let name = name_from(&path);
                            this.name
                                .update(cx, |input, cx| input.set_value(name, window, cx));
                        }
                        this.error = None;
                    }
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            },
        );
    }

    fn save(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let text = |input: &Entity<InputState>| input.read(cx).value().trim().to_string();
        let args = |input: &Entity<TextareaState>| lines(&input.read(cx).value());
        let (name, executable) = (text(&self.name), text(&self.executable));
        let patcher = Some(text(&self.patcher)).filter(|path| !path.is_empty());
        let (game_args, patcher_args) = (args(&self.game_args), args(&self.patcher_args));
        let (runner, strategy, webview2) = (self.runner.clone(), self.strategy, self.webview2);
        let id = self.server.as_ref().map(|server| server.id.clone());
        let result = self.launcher.update(cx, |launcher, cx| {
            launcher.put_server(
                id.as_deref(),
                |server| {
                    server.name = name;
                    server.executable_path = executable;
                    server.patcher_path = patcher;
                    server.runner = runner;
                    server.launch.strategy = strategy;
                    server.launch.game_args = game_args;
                    server.launch.patcher_args = patcher_args;
                    server.launch.require_webview2 = webview2;
                },
                cx,
            )
        });
        match result {
            Ok(()) => cx.emit(Closed::Done),
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn render_runner(&self, cx: &mut Context<Self>) -> Div {
        let launcher = self.launcher.read(cx);
        let default = launcher
            .settings
            .as_ref()
            .map(|settings| runner_name(launcher, &settings.default_runner))
            .unwrap_or_default();
        let default: SharedString = format!("Predeterminado · {default}").into();
        let mut options = vec![(default.clone(), String::new())];
        options.extend(
            launcher
                .runners
                .iter()
                .map(|runner| (runner.name.clone().into(), runner.path.clone())),
        );
        let current = match &self.runner {
            Some(path) => runner_name(launcher, path).into(),
            None => default,
        };
        // An installed game keeps the runner that installed it.
        let fixed = self
            .server
            .as_ref()
            .is_some_and(|server| server.installation.is_some());
        let this = cx.weak_entity();
        field("Runner de este servidor")
            .child(picker(
                "runner",
                current,
                options,
                fixed,
                move |path, cx| {
                    let runner = Some(path.to_string()).filter(|path| !path.is_empty());
                    this.update(cx, |this, cx| {
                        this.runner = runner;
                        cx.notify();
                    })
                    .ok();
                },
            ))
            .child(caption(if fixed {
                "Este juego usa el runner con el que se instaló. Para otro, instálalo de nuevo."
            } else {
                "Cada runner tiene su propio entorno. Cambiarlo no modifica el anterior."
            }))
    }

    fn render_strategy(&self, cx: &mut Context<Self>) -> Div {
        let label = match self.strategy {
            LaunchStrategy::Direct => DIRECT,
            LaunchStrategy::Patcher => PATCHER,
        };
        let options = [DIRECT, PATCHER].map(|name| (name.into(), name.to_string()));
        let this = cx.weak_entity();
        field("Al jugar").child(picker(
            "strategy",
            label,
            options.into(),
            false,
            move |name, cx| {
                let strategy = if name == PATCHER {
                    LaunchStrategy::Patcher
                } else {
                    LaunchStrategy::Direct
                };
                this.update(cx, |this, cx| {
                    this.strategy = strategy;
                    cx.notify();
                })
                .ok();
            },
        ))
    }
}

impl Render for ServerForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let adding = self.server.is_none();
        let busy = self.launcher.read(cx).busy();
        let path = |label, input: &Entity<InputState>, patcher: bool, cx: &mut Context<Self>| {
            field(label).child(
                h_flex()
                    .gap_2()
                    .child(Input::new(input).aria_label(label))
                    .child(
                        Button::new(if patcher { "browse-patcher" } else { "browse" })
                            .label("Buscar...")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.browse(patcher, window, cx)
                            })),
                    ),
            )
        };
        panel(if adding { "Agregar servidor" } else { "Editar servidor" })
            .when(adding, |form| {
                form.child(
                    h_flex()
                        .gap_3()
                        .child(caption("¿Todavía no instalas el juego?").flex_1())
                        .child(
                            Button::new("use-installer")
                                .small()
                                .label("Tengo un instalador")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed::Install))),
                        ),
                )
            })
            .child(field("Nombre").child(Input::new(&self.name).aria_label("Nombre")))
            .child(path("Ejecutable del juego", &self.executable, false, cx))
            .child(path("Patcher", &self.patcher, true, cx))
            .child(
                h_flex()
                    .gap_4()
                    .items_start()
                    .child(self.render_runner(cx).flex_1().min_w_0())
                    .child(self.render_strategy(cx).flex_1().min_w_0()),
            )
            .child(
                h_flex()
                    .gap_4()
                    .items_start()
                    .child(
                        field("Argumentos del juego")
                            .flex_1()
                            .min_w_0()
                            .child(Textarea::new(&self.game_args)),
                    )
                    .child(
                        field("Argumentos del patcher")
                            .flex_1()
                            .min_w_0()
                            .child(Textarea::new(&self.patcher_args)),
                    ),
            )
            .child(caption(
                "Un argumento por línea. Para datos que no quieres guardar, como tu usuario o clave, escribe ${usuario}: se pide cada vez que juegas.",
            ))
            .child(
                Checkbox::new("webview2")
                    .label("Instalar Microsoft Edge WebView2 (para patchers con interfaz web)")
                    .checked(self.webview2)
                    .on_change(cx.listener(|this, on: &bool, _, cx| {
                        this.webview2 = *on;
                        cx.notify();
                    })),
            )
            .when_some(self.error.clone(), |form, error| {
                form.child(caption(error).text_color(rgb(BAD)))
            })
            .child(
                h_flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("cancel-server")
                            .ghost()
                            .label("Cancelar")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed::Done))),
                    )
                    .child(
                        Button::new("save-server")
                            .primary()
                            .label("Guardar")
                            .disabled(busy)
                            .on_click(cx.listener(Self::save)),
                    ),
            )
    }
}

/// One argument per line, exactly as typed: spaces inside a line belong to that argument.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn each_line_is_one_argument() {
        assert_eq!(
            lines("-1rag1\r\n\n  \n--dir=C:\\Mis juegos\n${clave}"),
            ["-1rag1", "--dir=C:\\Mis juegos", "${clave}"]
        );
    }
}
