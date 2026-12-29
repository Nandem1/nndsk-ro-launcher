use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::dependency::RuntimeCheckSeverity;
use ro_launcher_app::models::environment::{
    EnvironmentAction, EnvironmentDomain, EnvironmentIntent, EnvironmentIssue, HostFamily,
};
use ro_launcher_app::models::game_client::GameClientStatus;
use ro_launcher_app::models::launch::LaunchValues;

use super::controls::confirm;
use super::{Shell, caption, details_button, dot, panel};
use crate::launcher::{Activity, Environment, Rebuild};
use crate::theme::*;

impl Shell {
    pub(super) fn render_play(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let ready = launcher.ready();
        let running = launcher
            .selected
            .as_ref()
            .is_some_and(|server| launcher.is_playing(server));
        let label = match launcher.activity {
            Activity::Loading => "Cargando...",
            Activity::Saving => "Guardando...",
            Activity::Preparing => "Preparando...",
            Activity::Importing => "Importando...",
            Activity::Launching => "Iniciando...",
            Activity::Idle if !launcher.loaded() => "Reintentar",
            Activity::Idle => match &launcher.environment {
                Environment::Checking => "Comprobando entorno...",
                Environment::Failed(_) => "Volver a comprobar",
                _ if !ready => "Preparar entorno",
                _ if running => "Abrir otro cliente",
                _ => "Jugar",
            },
        };
        let disabled = launcher.busy()
            || (launcher.loaded() && launcher.selected.is_none())
            || matches!(launcher.environment, Environment::Checking);
        v_flex()
            .gap_2()
            .when_some(launcher.progress.clone(), |column, progress| {
                column
                    .child(
                        h_flex()
                            .justify_between()
                            .child(caption(progress.step))
                            .child(caption(format!("{}%", progress.percent))),
                    )
                    .child(Progress::new("preparation").value(progress.percent as f32))
            })
            .children(
                self.fields
                    .iter()
                    .map(|(_, input)| Input::new(input).into_any_element()),
            )
            .child(
                Button::new("play")
                    .primary()
                    .large()
                    .label(label)
                    .disabled(disabled)
                    .on_click(cx.listener(Self::play)),
            )
            .when_some(launcher.error.clone(), |column, error| {
                column.child(div().text_size(px(12.)).text_color(rgb(BAD)).child(error))
            })
    }

    fn play(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        if !launcher.loaded() {
            self.launcher.update(cx, |launcher, cx| launcher.load(cx));
            return;
        }
        if matches!(launcher.environment, Environment::Failed(_)) {
            self.launcher.update(cx, |launcher, cx| {
                launcher.check_environment(cx);
                cx.notify();
            });
            return;
        }
        let (ready, required) = (launcher.ready(), launcher.required_fields());
        let selected = launcher.selected.clone();
        let asked = self.fields.iter().map(|(name, _)| name);
        if ready && !required.is_empty() && !asked.eq(required.iter()) {
            self.fields_for = selected;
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

    fn confirm_rebuild(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        let (Some(rebuild), Some(server), Environment::Known(status)) = (
            launcher.rebuild(),
            launcher.selected_server(),
            &launcher.environment,
        ) else {
            return;
        };
        let (id, name, path) = (server.id.clone(), &server.name, &status.prefix_path);
        let (question, detail, action) = match rebuild {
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
                    launcher.start_rebuild(&id, rebuild, cx);
                });
            },
        );
    }

    pub(super) fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let mut panel = panel("Entorno");
        match &launcher.environment {
            Environment::Unknown => {
                panel = panel.child(caption("Elige un servidor para revisar su entorno."));
            }
            Environment::Checking => panel = panel.child(caption("Comprobando...")),
            Environment::Failed(error) => {
                panel = panel.child(line(BAD, error.clone()));
            }
            Environment::Known(status) => {
                let (color, summary) = if status.ready_to_launch {
                    (OK, "Listo para jugar")
                } else if status.can_setup {
                    (WARN, "Falta preparar el entorno")
                } else {
                    (BAD, "Hay requisitos pendientes")
                };
                let rebuild = launcher.rebuild().map(|rebuild| {
                    Button::new("rebuild")
                        .xsmall()
                        .ghost()
                        .label(match rebuild {
                            Rebuild::Reset => "Rearmar entorno",
                            Rebuild::Repair => "Reparar entorno",
                        })
                        .on_click(cx.listener(Self::confirm_rebuild))
                });
                let environment = status.environment.as_ref();
                let explained = environment.filter(|environment| !environment.issues.is_empty());
                // A preparation solves the rest; this is what the player has to solve.
                let open = self.details || color == BAD;
                panel = panel.child(
                    h_flex()
                        .gap_2()
                        .child(line(color, summary).flex_1())
                        .children(rebuild)
                        .when(explained.is_some() && color != BAD, |row| {
                            row.child(details_button("environment-details", open).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.details = !this.details;
                                    cx.notify();
                                }),
                            ))
                        }),
                );
                if let Some(environment) = explained.filter(|_| open) {
                    panel = panel
                        .children(environment.issues.iter().map(render_issue))
                        .children(environment.actions.iter().filter_map(render_packages));
                }
            }
        }
        let clients: Vec<_> = launcher.clients.clone();
        panel.children(clients.into_iter().map(|client| {
            let id = client.client_id.clone();
            let state = match client.status {
                GameClientStatus::Launching => "iniciando",
                GameClientStatus::Running => "en juego",
                GameClientStatus::Stopping => "cerrando",
            };
            h_flex()
                .gap_3()
                .child(dot(OK))
                .child(
                    div()
                        .flex_1()
                        .child(format!("{} · {state}", client.server_name)),
                )
                .child(
                    Button::new(SharedString::from(format!("stop-{id}")))
                        .small()
                        .label("Cerrar")
                        .disabled(client.status == GameClientStatus::Stopping)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let id = id.clone();
                            this.launcher
                                .update(cx, |launcher, cx| launcher.stop(id, cx));
                        })),
                )
        }))
    }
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

fn render_packages(action: &EnvironmentAction) -> Option<Div> {
    let EnvironmentAction::HostGuide { family, packages } = action else {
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
                    .child(
                        Button::new("copy-packages")
                            .xsmall()
                            .label("Copiar")
                            .on_click(move |_, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                            }),
                    ),
            ),
    )
}

fn line(color: u32, text: impl Into<SharedString>) -> Div {
    h_flex()
        .gap_3()
        .child(dot(color))
        .child(div().flex_1().min_w_0().child(text.into()))
}
