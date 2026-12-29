use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Shell, caption, panel};
use crate::theme::*;

impl Shell {
    pub(super) fn render_servers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let busy = launcher.busy();
        let selected = launcher.selected.clone();
        let servers: Vec<_> = launcher
            .servers
            .iter()
            .map(|server| (server.id.clone(), server.name.clone()))
            .collect();
        let empty = servers.is_empty();
        let mut rows = Vec::with_capacity(servers.len());
        for (id, name) in servers {
            let active = selected.as_ref() == Some(&id);
            rows.push(self.render_server(id, name, active, busy, cx));
        }
        panel("Servidor")
            .flex_1()
            .min_h_0()
            .child(
                v_flex()
                    .id("servers")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_1()
                    .when(empty && !self.adding, |list| {
                        list.child(caption(
                            "Todavía no hay servidores. Agrega uno con el ejecutable de su cliente.",
                        ))
                    })
                    .children(rows),
            )
            .map(|panel| {
                if self.adding {
                    panel.child(self.render_add_form(busy, cx))
                } else {
                    panel.child(
                        Button::new("add-server")
                            .icon(IconName::Plus)
                            .label("Agregar servidor")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adding = true;
                                cx.notify();
                            })),
                    )
                }
            })
    }

    fn render_server(
        &self,
        id: String,
        name: String,
        active: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let confirming = self.removing.as_ref() == Some(&id);
        let select = id.clone();
        h_flex()
            .id(SharedString::from(format!("server-{id}")))
            .gap_3()
            .px_3()
            .py_2()
            .rounded(px(9.))
            .cursor_pointer()
            .when(active, |row| row.bg(rgb(RAISED)))
            .hover(|row| row.bg(rgb(RAISED)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.removing = None;
                this.fields.clear();
                let id = select.clone();
                this.launcher
                    .update(cx, |launcher, cx| launcher.select(id, cx));
            }))
            .child(
                div()
                    .flex_none()
                    .size(px(16.))
                    .rounded_full()
                    .border_1()
                    .border_color(rgb(if active { ACCENT } else { OUTLINE }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(active, |radio| radio.child(super::dot(ACCENT))),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                Button::new(SharedString::from(format!("remove-{id}")))
                    .ghost()
                    .xsmall()
                    .disabled(busy)
                    .map(|button| {
                        if confirming {
                            button.label("¿Quitar?")
                        } else {
                            button.icon(IconName::Close).tooltip("Quitar de la lista")
                        }
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if this.removing.as_ref() == Some(&id) {
                            this.removing = None;
                            this.launcher
                                .update(cx, |launcher, cx| launcher.remove_server(&id, cx));
                        } else {
                            this.removing = Some(id.clone());
                        }
                        cx.notify();
                    })),
            )
    }

    fn render_add_form(&self, busy: bool, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_2()
            .child(Input::new(&self.name))
            .child(Input::new(&self.executable))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("browse")
                            .label("Buscar...")
                            .on_click(cx.listener(Self::browse)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("cancel-add")
                            .ghost()
                            .label("Cancelar")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.adding = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("save-server")
                            .primary()
                            .label("Guardar")
                            .disabled(busy)
                            .on_click(cx.listener(Self::save_server)),
                    ),
            )
    }

    fn browse(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Elegir ejecutable".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = chosen.await else { return };
            this.update_in(cx, |this, window, cx| match result {
                Ok(paths) => {
                    if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                        this.executable.update(cx, |input, cx| {
                            input.set_value(path.to_string_lossy().into_owned(), window, cx);
                        });
                    }
                }
                // No file portal on this desktop: the path can still be typed.
                Err(error) => this.launcher.update(cx, |launcher, cx| {
                    launcher.error = Some(format!("No se pudo abrir el selector: {error}"));
                    cx.notify();
                }),
            })
            .ok();
        })
        .detach();
    }

    fn save_server(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value();
        let executable = self.executable.read(cx).value();
        let accepted = self.launcher.update(cx, |launcher, cx| {
            launcher.add_server(&name, &executable, cx)
        });
        if accepted {
            self.adding = false;
            for input in [&self.name, &self.executable] {
                input.update(cx, |input, cx| input.set_value("", window, cx));
            }
        }
        cx.notify();
    }
}
