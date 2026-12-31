use std::collections::HashMap;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, IconName, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::dependency::RuntimeCheckSeverity;
use ro_launcher_app::models::environment::{
    EnvironmentAction, EnvironmentDomain, EnvironmentIntent, EnvironmentIssue, HostFamily,
};
use ro_launcher_app::models::game_client::{GameClientSnapshot, GameClientStatus};
use ro_launcher_app::models::launch::LaunchValues;

use super::controls::confirm;
use super::loading::{HEADER, SLOT, loading_buttons, loading_page};
use super::motion::unfold;
use super::{Shell, action, caption, card, disclosure, dot, heading, notice, runner_name};
use crate::launcher::{Activity, Environment, Launcher, Rebuild, Standing};
use crate::theme::*;

impl Shell {
    /// The selected server: how it is, what to do next and its tools.
    pub(super) fn render_server(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let launcher = self.launcher.read(cx);
        let Some(server) = launcher.selected_server() else {
            return self.render_welcome(cx).into_any_element();
        };
        let clients: Vec<_> = launcher
            .clients
            .iter()
            .filter(|client| client.server_id == server.id)
            .cloned()
            .collect();
        let settings = launcher.settings.as_ref();
        let runner = server
            .runner
            .as_deref()
            .or(settings.map(|settings| settings.default_runner.as_str()))
            .map(|path| runner_name(launcher, path))
            .unwrap_or_default();
        let (color, state) = describe(launcher, &clients);
        // Not while playing: what matters then is the game.
        let state = if clients.is_empty() {
            format!("{state} · {runner}")
        } else {
            state
        };
        let name = heading(server.name.clone());
        let warnings = match &launcher.environment {
            Environment::Known(status) if status.ready_to_launch => status
                .environment
                .as_ref()
                .map_or(0, |environment| environment.issues.len()),
            _ => 0,
        };
        let status = h_flex()
            .h(px(24.))
            .gap_2()
            .child(dot(color))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(MUTED))
                    .child(state),
            )
            .when(warnings > 0, |row| {
                let label = format!("Avisos del entorno ({warnings})");
                row.child(
                    disclosure("environment-details", self.details, label)
                        .on_click(cx.listener(Self::toggle_details)),
                )
            });
        card()
            .id("server-card")
            .test_support()
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h(px(HEADER))
                            .justify_center()
                            .gap_1()
                            .child(name)
                            .child(status),
                    )
                    // On this side it takes room from the name: the rest stays where it was, and
                    // closing is never where playing was a moment ago.
                    .children(match clients.as_slice() {
                        [client] => Some(
                            stop_button(client, "Cerrar juego", cx)
                                .h(px(40.))
                                .px_4(),
                        ),
                        _ => None,
                    })
                    .child(self.render_menu(cx))
                    .child(self.render_play(!clients.is_empty(), cx)),
            )
            .child(
                v_flex()
                    .child(self.render_slot(cx))
                    .children(self.render_details(window, cx)),
            )
            .when(!self.fields.is_empty(), |card| {
                card.child(
                    v_flex()
                        .gap_2()
                        .child(if self.fields_missing {
                            caption("Completa todos los datos para jugar. No se guardan.")
                                .text_color(rgb(WARN))
                        } else {
                            caption(
                                "Este servidor pide estos datos cada vez que juegas. No se guardan.",
                            )
                        })
                        .child(h_flex().gap_2().children(
                            self.fields.iter().map(|(name, input)| {
                                let input = Input::new(input).aria_label(name.clone());
                                div().flex_1().min_w_0().child(input)
                            }),
                        )),
                )
            })
            .when(clients.len() > 1, |card| {
                card.children(
                    clients
                        .iter()
                        .enumerate()
                        .map(|(index, client)| self.render_client(index, client, cx)),
                )
            })
            .into_any_element()
    }

    /// Nothing to play yet.
    fn render_welcome(&self, cx: &mut Context<Self>) -> Div {
        let launcher = self.launcher.read(cx);
        if launcher.activity == Activity::Loading {
            return loading_page();
        }
        if !launcher.loaded() {
            return card()
                .child(heading("No se pudieron cargar tus datos"))
                .child(
                    h_flex().child(action("reload", "Reintentar").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.launcher.update(cx, |launcher, cx| launcher.load(cx));
                        },
                    ))),
                );
        }
        card()
            .child(heading("Agrega tu primer servidor"))
            .child(caption(
                "Elige el ejecutable del juego si ya lo tienes, o abre su instalador desde aquí.",
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        action("first-server", "Ya tengo el juego")
                            .primary()
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_server_form(None, window, cx);
                            })),
                    )
                    .child(action("first-installer", "Tengo un instalador").on_click(
                        cx.listener(|this, _, window, cx| this.open_install(None, window, cx)),
                    )),
            )
    }

    /// What is done now and then with a server.
    fn render_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let busy = launcher.busy();
        let selected = launcher.selected.clone().unwrap_or_default();
        let playing = launcher.is_playing(&selected);
        let rebuild = launcher.rebuild();
        let this = cx.weak_entity();
        h_flex()
            .gap_1()
            .child(
                Button::new("edit-server")
                    .small()
                    .h(px(32.))
                    .ghost()
                    .label("Editar")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let id = this.launcher.read(cx).selected.clone();
                        this.open_server_form(id.as_deref(), window, cx);
                    })),
            )
            .child(
                Button::new("server-menu")
                    .ghost()
                    .icon(IconName::Ellipsis)
                    .tooltip("Más opciones")
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let item = |label: &'static str, run: MenuAction| {
                            let this = this.clone();
                            PopupMenuItem::new(label).on_click(move |_, window, cx| {
                                this.update(cx, |this, cx| run(this, window, cx)).ok();
                            })
                        };
                        let rebuild = rebuild.map(|rebuild| match rebuild {
                            Rebuild::Reset => "Rearmar entorno...",
                            Rebuild::Repair => "Reparar entorno...",
                        });
                        menu.item(
                            item("Volver a comprobar", |this, _, cx| this.recheck(cx))
                                .disabled(busy),
                        )
                        .when_some(rebuild, |menu, label| {
                            menu.item(item(label, Self::confirm_rebuild))
                        })
                        .separator()
                        .item(
                            item("Quitar de la lista...", Self::confirm_removal)
                                .danger()
                                .disabled(busy || playing),
                        )
                    }),
            )
    }

    fn render_play(&self, running: bool, cx: &mut Context<Self>) -> Button {
        let launcher = self.launcher.read(cx);
        let standing = launcher.selected_standing();
        let ready = match &launcher.environment {
            // Checking again rarely changes the answer, so the button keeps its words.
            Environment::Checking(_) => matches!(standing, Standing::Ready | Standing::Playing),
            _ => launcher.ready(),
        };
        let server = launcher.selected.clone().unwrap_or_default();
        let label = match launcher.activity {
            Activity::Loading => "Cargando...",
            Activity::Saving => "Guardando...",
            Activity::Preparing if launcher.is_preparing(&server) => "Preparando...",
            Activity::Importing => "Importando...",
            Activity::Launching => "Iniciando...",
            // Another server is being prepared: this one keeps its words and waits.
            Activity::Idle | Activity::Preparing => match &launcher.environment {
                _ if stuck(launcher) => "Volver a comprobar",
                Environment::Checking(_) if standing == Standing::Blocked => "Volver a comprobar",
                _ if !ready && standing == Standing::Checking => "Comprobando...",
                _ if !ready => "Preparar",
                _ if running => "Abrir otro cliente",
                _ => "Jugar",
            },
        };
        let disabled = launcher.busy() || matches!(launcher.environment, Environment::Checking(_));
        let play = Button::new("play")
            .label(label)
            .h(px(40.))
            // Its words change; what is next to it should not move.
            .w(px(160.))
            .disabled(disabled)
            .on_click(cx.listener(Self::play));
        // With a game open, the next thing is usually to close it.
        if running {
            play
        } else {
            play.primary().font_semibold()
        }
    }

    fn render_client(
        &self,
        index: usize,
        client: &GameClientSnapshot,
        cx: &mut Context<Self>,
    ) -> Div {
        h_flex()
            .gap_2()
            .child(dot(OK))
            .child(div().flex_1().child(format!(
                "Cliente {} · {}",
                index + 1,
                client_state(client)
            )))
            .child(stop_button(client, "Cerrar", cx).h(px(32.)).px_3())
    }

    /// The bottom of the card, always equally tall: whatever has to be read or used right now takes
    /// the same place, so nothing below moves when an answer arrives.
    fn render_slot(&self, cx: &mut Context<Self>) -> Div {
        let launcher = self.launcher.read(cx);
        let slot = v_flex()
            .pt_3()
            .min_h(px(SLOT + 13.))
            .justify_center()
            .border_t_1()
            .border_color(rgb(LINE_SOFT));
        let preparing = launcher
            .selected
            .as_deref()
            .is_some_and(|server| launcher.is_preparing(server));
        if preparing && (launcher.progress.is_some() || !launcher.ready()) {
            let (step, percent) = match &launcher.progress {
                Some(progress) => (progress.step.clone(), progress.percent),
                None => ("Preparando...".into(), 0),
            };
            return slot.child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .gap_3()
                            .child(caption(step).flex_1().min_w_0().truncate())
                            .child(caption(format!("{percent}%")).font_family(MONO)),
                    )
                    .child(Progress::new("preparation").value(percent as f32)),
            );
        }
        if let Environment::Failed(error) = &launcher.environment {
            return slot.child(notice(BAD).child(div().flex_1().min_w_0().child(error.clone())));
        }
        match launcher.selected_standing() {
            Standing::Unprepared => slot.child(
                notice(WARN)
                    .h(px(SLOT))
                    .child(div().flex_1().min_w_0().truncate().child(
                        "Hay que preparar este servidor antes de jugar. Se descarga e instala lo que falte.",
                    ))
                    .child(
                        disclosure("environment-details", self.details, "Detalles")
                            .on_click(cx.listener(Self::toggle_details)),
                    ),
            ),
            Standing::Blocked => slot.child(
                notice(BAD)
                    .h(px(SLOT))
                    .child("Hay algo que resolver antes de jugar:"),
            ),
            Standing::Ready | Standing::Playing => slot.child(self.tools.clone()),
            Standing::Checking | Standing::Unknown => slot.child(loading_buttons()),
        }
    }

    /// What was found in the environment, explained. It stays, dimmed, while it is checked again.
    fn render_details(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let launcher = self.launcher.read(cx);
        let (status, checking) = match &launcher.environment {
            Environment::Known(status) => (status, false),
            Environment::Checking(Some(status)) => (status, true),
            _ => return None,
        };
        let environment = status.environment.as_ref()?;
        if environment.issues.is_empty() {
            return None;
        }
        // A preparation solves the rest; this is what the player has to solve.
        let open = self.details || Standing::of(status) == Standing::Blocked;
        let details = v_flex()
            .pt_3()
            .gap_3()
            .when(checking, |details| details.opacity(0.5))
            .children(environment.issues.iter().map(render_issue))
            .children(environment.actions.iter().filter_map(render_packages));
        let id = format!("details-{}", launcher.selected.as_deref()?);
        unfold(id, open, window, cx, |_| details)
    }

    fn toggle_details(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.details = !self.details;
        cx.notify();
    }

    fn recheck(&mut self, cx: &mut Context<Self>) {
        self.launcher.update(cx, |launcher, cx| {
            launcher.check_environment(cx);
            cx.notify();
        });
    }

    fn confirm_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(server) = self.launcher.read(cx).selected_server() else {
            return;
        };
        let id = server.id.clone();
        // The storage only lists what the launcher made, not a folder the player chose.
        let custom = server.wine_prefix.is_some();
        confirm(
            &format!("¿Quitar {} de la lista?", server.name),
            if custom {
                "El juego y su entorno siguen en tu disco. Se pierden sus ajustes de combate."
            } else {
                "El juego y sus entornos siguen en tu disco: puedes ver cuánto ocupan en Ajustes → Almacenamiento. Se pierden sus ajustes de combate."
            },
            "Quitar",
            window,
            cx,
            move |this: &mut Self, cx| {
                this.show_main(cx);
                this.launcher
                    .update(cx, |launcher, cx| launcher.remove_server(&id, cx));
            },
        );
    }

    fn play(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        if stuck(launcher) {
            self.recheck(cx);
            return;
        }
        let (ready, required) = (launcher.ready(), launcher.required_fields());
        let selected = launcher.selected.clone();
        let asked = self.fields.iter().map(|(name, _)| name);
        if ready && !required.is_empty() && !asked.eq(required.iter()) {
            self.fields_for = selected;
            self.fields_missing = false;
            self.fields = required
                .into_iter()
                .map(|name| {
                    let input = cx.new(|cx| {
                        InputState::new(window, cx)
                            .placeholder(name.clone())
                            .masked(true)
                    });
                    (name, input)
                })
                .collect();
            if let Some((_, first)) = self.fields.first() {
                first.update(cx, |input, cx| input.focus(window, cx));
            }
            cx.notify();
            return;
        }
        let empty = |(_, input): &&(String, Entity<InputState>)| input.read(cx).value().is_empty();
        let empty = self
            .fields
            .iter()
            .find(empty)
            .map(|(_, input)| input.clone());
        self.fields_missing = empty.is_some();
        if let Some(input) = empty {
            // What was already typed stays.
            input.update(cx, |input, cx| input.focus(window, cx));
            cx.notify();
            return;
        }
        // Taken, not copied: credentials are typed for one launch.
        let values: HashMap<_, _> = std::mem::take(&mut self.fields)
            .into_iter()
            .map(|(name, input)| (name, input.read(cx).value().to_string()))
            .collect();
        self.launcher.update(cx, |launcher, cx| {
            launcher.play(LaunchValues::new(values), cx)
        });
    }

    fn confirm_rebuild(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plan) = self.launcher.read(cx).plan_rebuild() else {
            return;
        };
        let (name, path) = (&plan.target.server.name, &plan.path);
        let (question, detail, action) = match plan.kind {
            Rebuild::Reset => (
                format!("¿Rearmar el entorno de {name}?"),
                format!("Se borra únicamente {path} y se vuelve a construir. Tu juego no se toca."),
                "Rearmar",
            ),
            Rebuild::Repair => (
                format!("¿Reparar el entorno de {name}?"),
                format!("No se borra {path}: sólo se instalan o actualizan sus componentes."),
                "Reparar",
            ),
        };
        confirm(
            &question,
            &detail,
            action,
            window,
            cx,
            move |this: &mut Self, cx| {
                this.launcher.update(cx, |launcher, cx| {
                    launcher.start_rebuild(plan, cx);
                });
            },
        );
    }
}

type MenuAction = fn(&mut Shell, &mut Window, &mut Context<Shell>);

/// Whether all that can be done is to look again, once the player solved it.
fn stuck(launcher: &Launcher) -> bool {
    match &launcher.environment {
        Environment::Failed(_) => true,
        Environment::Known(status) => Standing::of(status) == Standing::Blocked,
        Environment::Unknown | Environment::Checking(_) => false,
    }
}

/// The state of the selected server in a few words.
fn describe(launcher: &Launcher, clients: &[GameClientSnapshot]) -> (u32, String) {
    match clients {
        [] => {}
        [client] => return (OK, capitalized(client_state(client))),
        _ => {
            return (
                OK,
                format!("En juego · {} clientes abiertos", clients.len()),
            );
        }
    }
    let (color, state) = match &launcher.environment {
        Environment::Unknown | Environment::Checking(_) => (OUTLINE, "Comprobando"),
        Environment::Failed(_) => (BAD, "No se pudo comprobar"),
        Environment::Known(status) => match Standing::of(status) {
            Standing::Ready => (OK, "Listo para jugar"),
            Standing::Unprepared => (WARN, "Falta preparar"),
            _ => (BAD, "Necesita tu atención"),
        },
    };
    (color, state.into())
}

fn client_state(client: &GameClientSnapshot) -> &'static str {
    match client.status {
        GameClientStatus::Launching => "iniciando",
        GameClientStatus::Running => "en juego",
        GameClientStatus::Stopping => "cerrando",
    }
}

fn capitalized(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

fn stop_button(
    client: &GameClientSnapshot,
    label: &'static str,
    cx: &mut Context<Shell>,
) -> Button {
    let id = client.client_id.clone();
    Button::new(SharedString::from(format!("stop-{id}")))
        .label(label)
        .disabled(client.status == GameClientStatus::Stopping)
        .on_click(cx.listener(move |this, _, _, cx| {
            let id = id.clone();
            this.launcher
                .update(cx, |launcher, cx| launcher.stop(id, cx));
        }))
}

/// What is wrong, when it matters and what to do about it.
fn render_issue(issue: &EnvironmentIssue) -> Div {
    let color = match issue.severity {
        RuntimeCheckSeverity::Error => BAD,
        RuntimeCheckSeverity::Ok => OK,
        RuntimeCheckSeverity::Warning | RuntimeCheckSeverity::Pending => WARN,
    };
    let advice = issue.remediation.as_ref().map(|text| caption(text.clone()));
    v_flex()
        .gap_1()
        .child(line(color, issue.title.clone()))
        .child(
            v_flex()
                .pl(px(20.))
                .child(caption(scope(issue)).text_color(rgb(color)))
                .child(caption(issue.message.clone()))
                .children(advice),
        )
}

fn scope(issue: &EnvironmentIssue) -> &'static str {
    let affects = |intent| issue.affects.contains(&intent);
    if issue.domain == EnvironmentDomain::Compatibility {
        "Recomendación de compatibilidad"
    } else if affects(EnvironmentIntent::Launch) {
        "Para jugar y preparar"
    } else if affects(EnvironmentIntent::Prepare) {
        "Para preparar o rearmar"
    } else {
        "Función opcional"
    }
}

fn render_packages(needed: &EnvironmentAction) -> Option<Div> {
    let EnvironmentAction::HostGuide { family, packages } = needed else {
        return None;
    };
    if packages.is_empty() {
        return None;
    }
    let copied = packages.join(" ");
    Some(
        v_flex()
            .gap_1()
            .child(caption(match family {
                HostFamily::Arch => "Paquetes sugeridos para Arch y derivados:",
                HostFamily::Other => "Paquetes que necesita tu sistema:",
            }))
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(MONO)
                            .text_size(px(12.))
                            .child(copied.clone()),
                    )
                    .child(action("copy-packages", "Copiar").on_click(move |_, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                    })),
            ),
    )
}

fn line(color: u32, text: impl Into<SharedString>) -> Div {
    h_flex()
        .gap_3()
        .child(dot(color))
        .child(div().flex_1().min_w_0().child(text.into()))
}
