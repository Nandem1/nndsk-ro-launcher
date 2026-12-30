//! What the system has to allow before the tools work, said once for the three of them.

use std::time::Duration;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::label::Label;
use gpui_kit::component::{Disableable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::dependency::{InputAccess, InputStep};

use super::CombatView;
use crate::launcher::InputCheck;
use crate::theme::*;
use crate::ui::{action, caption, card, dot};

const COPIED_FOR: Duration = Duration::from_secs(2);

impl CombatView {
    pub(super) fn render_permission(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let launcher = self.launcher.read(cx);
        let check = launcher.input_check;
        let Some(step) = launcher.input.step.clone() else {
            let playing = launcher.playing().is_some();
            return (check == InputCheck::Granted).then(|| {
                let text = if playing {
                    "Permiso listo. Cierra el juego y ábrelo otra vez para usar las herramientas."
                } else {
                    "Permiso listo. Las herramientas funcionarán al abrir el juego."
                };
                card()
                    .id("permission-given")
                    .test_support()
                    .py_3()
                    .child(h_flex().gap_3().child(dot(OK)).child(text))
                    .into_any_element()
            });
        };
        let (title, text) = words(&launcher.input, &step);
        let recheck = action("check-input", "Comprobar de nuevo")
            .disabled(check == InputCheck::Checking)
            .on_click(cx.listener(|this, _, _, cx| {
                this.launcher
                    .update(cx, |launcher, cx| launcher.check_input(cx));
            }));
        let heading = h_flex()
            .gap_3()
            .child(dot(WARN))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(15.))
                    .font_semibold()
                    .child(told(title)),
            )
            // Its room is always there, so the answer does not push the title.
            .child(
                caption(if check == InputCheck::Unchanged {
                    "Todavía falta"
                } else {
                    ""
                })
                .flex_none()
                .w(px(80.))
                .text_right()
                .text_color(rgb(WARN)),
            )
            .child(recheck);
        let body = v_flex().gap_2().pl(px(20.)).child(told(text));
        let body = match step {
            InputStep::Run {
                commands,
                restart,
                exposes_keyboard,
            } => body
                .child(self.render_commands(commands.join("\n"), cx))
                .child(if restart {
                    "Pégalo en una terminal y después reinicia el equipo."
                } else {
                    "Pégalo en una terminal, cierra tu sesión de Linux y vuelve a entrar. Cerrar RO-Launcher no basta."
                })
                .when(exposes_keyboard, |body| {
                    body.child(caption(
                        "Ten en cuenta que así cualquier programa que abras podrá leer lo que escribes.",
                    ))
                }),
            InputStep::Unsupported(answer) => {
                body.child(caption(answer).font_family(MONO))
            }
            InputStep::SignInAgain | InputStep::Restart => body,
        };
        Some(card().gap_2().child(heading).child(body).into_any_element())
    }

    fn render_commands(&self, text: String, cx: &mut Context<Self>) -> Div {
        let label = if self.copied { "Copiado" } else { "Copiar" };
        h_flex()
            .gap_3()
            .p_2()
            .pl_3()
            .rounded(px(9.))
            .bg(rgb(FIELD))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(MONO)
                    .text_size(px(12.))
                    .child(text.clone()),
            )
            .child(
                action("copy-input-commands", label)
                    .min_w(px(76.))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                        this.copied = true;
                        cx.notify();
                        cx.spawn(async move |this, cx| {
                            cx.background_executor().timer(COPIED_FOR).await;
                            this.update(cx, |this, cx| {
                                this.copied = false;
                                cx.notify();
                            })
                        })
                        .detach();
                    })),
            )
    }
}

/// What the player has to know, also read aloud and found by the tests.
fn told(text: impl Into<SharedString>) -> Label {
    Label::new(text).text_color(rgb(INK)).line_height(phi())
}

fn words(input: &InputAccess, step: &InputStep) -> (String, &'static str) {
    let all = !input.can_press;
    let tools = if all {
        "AutoPot, AutoBuff y Spammer"
    } else {
        "Spammer"
    };
    match step {
        InputStep::Run { .. } if all => (
            format!("{tools} necesitan un permiso"),
            "Puedes jugar igual, pero no funcionarán hasta que se lo des.",
        ),
        InputStep::Run { .. } => (
            format!("{tools} necesita un permiso"),
            "Puedes jugar igual, pero no funcionará hasta que se lo des.",
        ),
        InputStep::SignInAgain => (
            format!("Vuelve a iniciar sesión para usar {tools}"),
            "El permiso ya está dado. Cierra tu sesión de Linux y vuelve a entrar; cerrar RO-Launcher no basta. Si sigue igual, reinicia el equipo.",
        ),
        InputStep::Restart => (
            format!("Reinicia el equipo para usar {tools}"),
            "El permiso ya está dado y se aplica al reiniciar. Si ya reiniciaste y sigue igual, tu sistema necesita otra configuración.",
        ),
        InputStep::Unsupported(_) => (
            format!("Tu sistema no permite usar {tools}"),
            "Puedes jugar igual. RO-Launcher no sabe cómo dar este permiso aquí; esto es lo que respondió el sistema:",
        ),
    }
}
