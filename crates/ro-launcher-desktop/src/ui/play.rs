use std::collections::HashMap;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::dependency::RuntimeCheckSeverity;
use ro_launcher_app::models::game_client::GameClientStatus;
use ro_launcher_app::models::launch::LaunchValues;

use super::{Shell, caption, dot, panel};
use crate::launcher::{Activity, Environment};
use crate::theme::*;

impl Shell {
    pub(super) fn render_play(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let ready =
            matches!(&launcher.environment, Environment::Known(status) if status.ready_to_launch);
        let running = launcher
            .clients
            .iter()
            .any(|client| Some(&client.server_id) == launcher.selected.as_ref());
        let label = match launcher.activity {
            Activity::Loading => "Cargando...",
            Activity::Saving => "Guardando...",
            Activity::Preparing => "Preparando...",
            Activity::Launching => "Iniciando...",
            Activity::Idle => match &launcher.environment {
                Environment::Checking => "Comprobando entorno...",
                Environment::Failed(_) => "Volver a comprobar",
                _ if !ready => "Preparar entorno",
                _ if running => "Abrir otro cliente",
                _ => "Jugar",
            },
        };
        let disabled = launcher.busy()
            || launcher.selected.is_none()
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
        let required = self.launcher.read(cx).required_fields();
        let ready = matches!(
            &self.launcher.read(cx).environment,
            Environment::Known(status) if status.ready_to_launch
        );
        let asked = self.fields.iter().map(|(name, _)| name);
        if ready && !required.is_empty() && !asked.eq(required.iter()) {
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
                panel = panel.child(line(color, summary));
                let issues = status
                    .environment
                    .iter()
                    .flat_map(|environment| &environment.issues);
                for issue in issues {
                    let color = match issue.severity {
                        RuntimeCheckSeverity::Error => BAD,
                        RuntimeCheckSeverity::Ok => OK,
                        RuntimeCheckSeverity::Warning | RuntimeCheckSeverity::Pending => WARN,
                    };
                    panel = panel.child(line(color, issue.title.clone()));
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

fn line(color: u32, text: impl Into<SharedString>) -> impl IntoElement {
    h_flex()
        .gap_3()
        .child(dot(color))
        .child(div().flex_1().min_w_0().child(text.into()))
}
