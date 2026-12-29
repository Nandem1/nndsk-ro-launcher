use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::install::status_text;
use super::{Shell, caption, dot, panel};
use crate::theme::*;

impl Shell {
    pub(super) fn render_servers(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let busy = launcher.busy();
        let loaded = launcher.loaded();
        let selected = launcher.selected.clone();
        let servers: Vec<_> = launcher
            .servers
            .iter()
            .map(|server| (server.id.clone(), server.name.clone()))
            .collect();
        let installing: Vec<_> = self
            .installations
            .read(cx)
            .unfinished()
            .map(|draft| (draft.id.clone(), draft.name.clone(), draft.status))
            .collect();
        let failed = self.installations.read(cx).error.clone();
        let empty = servers.is_empty() && installing.is_empty();
        let mut rows = Vec::with_capacity(servers.len());
        for (id, name) in servers {
            let active = selected.as_ref() == Some(&id);
            rows.push(self.render_server(id, name, active, busy, cx));
        }
        let installing = installing.into_iter().map(|(id, name, status)| {
            row(format!("install-{id}"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_install(Some(id.clone()), window, cx);
                }))
                .child(dot(WARN).mx(px(4.)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(name))
                        .child(caption(status_text(status))),
                )
        });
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
                    .when(empty && loaded, |list| {
                        list.child(caption(
                            "Todavía no hay servidores. Agrega uno con el ejecutable de su cliente o con su instalador.",
                        ))
                    })
                    .children(rows)
                    .children(installing)
                    .when_some(failed, |list, error| {
                        list.child(caption(error).text_color(rgb(BAD))).child(
                            h_flex().child(
                                Button::new("retry-installations")
                                    .xsmall()
                                    .label("Volver a leer las instalaciones")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.installations
                                            .update(cx, |all, cx| all.refresh(cx));
                                    })),
                            ),
                        )
                    }),
            )
            .child(
                Button::new("add-server")
                    .icon(IconName::Plus)
                    .label("Agregar servidor")
                    .disabled(busy || !loaded)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_server_form(None, window, cx);
                    })),
            )
    }

    fn render_server(
        &self,
        id: String,
        name: String,
        active: bool,
        busy: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let playing = self.launcher.read(cx).is_playing(&id);
        let confirming = self.removing.as_ref() == Some(&id);
        let (select, edit) = (id.clone(), id.clone());
        row(format!("server-{id}"))
            .when(active, |row| row.bg(rgb(RAISED)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.show_main(cx);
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
                    .when(active, |radio| radio.child(dot(ACCENT))),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(
                Button::new(SharedString::from(format!("edit-{id}")))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Settings2)
                    .tooltip("Editar")
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_server_form(Some(&edit), window, cx);
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("remove-{id}")))
                    .ghost()
                    .xsmall()
                    .disabled(busy || playing)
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
                            this.show_main(cx);
                            this.launcher
                                .update(cx, |launcher, cx| launcher.remove_server(&id, cx));
                        } else {
                            this.removing = Some(id.clone());
                        }
                        cx.notify();
                    })),
            )
    }
}

fn row(id: String) -> Stateful<Div> {
    h_flex()
        .id(SharedString::from(id))
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(9.))
        .cursor_pointer()
        .hover(|row| row.bg(rgb(RAISED)))
}
