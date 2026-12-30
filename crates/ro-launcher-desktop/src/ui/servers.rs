//! The left side: the servers, each with what can be done about it, and the way to the settings.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, Icon, IconName, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::models::update::UpdatePhase;

use super::install::status_text;
use super::loading::loading_rows;
use super::{Page, Shell, action, caption, dot};
use crate::launcher::Standing;
use crate::theme::*;

impl Shell {
    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let launcher = self.launcher.read(cx);
        let loading = !launcher.loaded() && launcher.busy();
        let locked = launcher.busy() || !launcher.loaded();
        // A page of its own is on screen; no server is.
        let viewing = matches!(self.page, Page::Main | Page::Server(_));
        let servers: Vec<_> = launcher
            .servers
            .iter()
            .map(|server| {
                let active = viewing && launcher.selected.as_ref() == Some(&server.id);
                let standing = launcher.standing(&server.id);
                // Checking a ready one before playing is over at once; the rest takes a while.
                let preparing = launcher.is_preparing(&server.id)
                    && (launcher.progress.is_some() || standing != Standing::Ready);
                let (color, state) = if preparing {
                    (WARN, "Preparando...")
                } else {
                    describe(standing)
                };
                (server.id.clone(), server.name.clone(), active, color, state)
            })
            .collect();
        let installations = self.installations.read(cx);
        let installing: Vec<_> = installations
            .unfinished()
            .map(|draft| (draft.id.clone(), draft.name.clone(), draft.status))
            .collect();
        let failed = installations.error.clone();
        let servers = servers.into_iter().map(|(id, name, active, color, state)| {
            row(format!("server-{id}"), name, color, state, active).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.show_main(cx);
                    let id = id.clone();
                    this.launcher
                        .update(cx, |launcher, cx| launcher.select(id, cx));
                },
            ))
        });
        let installing = installing.into_iter().map(|(id, name, status)| {
            let row = row(
                format!("install-{id}"),
                name,
                WARN,
                status_text(status),
                false,
            );
            row.on_click(cx.listener(move |this, _, window, cx| {
                this.open_install(Some(id.clone()), window, cx);
            }))
        });
        v_flex()
            .w(px(240.))
            .flex_none()
            .gap_1()
            .child(
                h_flex()
                    .pl(px(10.))
                    .pr_1()
                    .h(px(32.))
                    .child(caption("Servidores").flex_1())
                    .child(
                        Button::new("add-server")
                            .ghost()
                            .icon(IconName::Plus)
                            .tooltip("Agregar servidor")
                            .disabled(locked)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_server_form(None, window, cx);
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("servers")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap_1()
                    .children(loading.then(loading_rows).into_iter().flatten())
                    .children(servers)
                    .children(installing)
                    .when_some(failed, |list, error| {
                        list.child(
                            v_flex()
                                .gap_2()
                                .p(px(10.))
                                .child(caption(error).text_color(rgb(BAD)))
                                .child(action("retry-installations", "Volver a leer").on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.installations.update(cx, |all, cx| all.refresh(cx));
                                    }),
                                )),
                        )
                    }),
            )
            .child(self.render_settings_link(cx))
    }

    fn render_settings_link(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let news = matches!(
            self.launcher.read(cx).update,
            Some(UpdatePhase::Available { .. } | UpdatePhase::ReadyToRestart { .. })
        );
        let active = matches!(self.page, Page::Settings);
        h_flex()
            .id("settings")
            .gap(px(10.))
            .px(px(10.))
            .h(px(38.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_color(rgb(if active { INK } else { MUTED }))
            .when(active, |row| row.bg(rgb(RAISED)))
            .hover(|row| row.bg(rgb(RAISED)).text_color(rgb(INK)))
            .child(Icon::new(IconName::Settings).small())
            .child(div().flex_1().child("Ajustes"))
            .child(if news {
                caption("Versión nueva").text_color(rgb(ACCENT))
            } else {
                caption(env!("CARGO_PKG_VERSION"))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.show_main(cx);
                this.page = Page::Settings;
            }))
    }
}

fn describe(standing: Standing) -> (u32, &'static str) {
    match standing {
        Standing::Unknown => (OUTLINE, "Sin comprobar"),
        Standing::Checking => (OUTLINE, "Comprobando..."),
        Standing::Ready => (OK, "Listo"),
        Standing::Unprepared => (WARN, "Falta preparar"),
        Standing::Blocked => (BAD, "Necesita tu atención"),
        Standing::Playing => (OK, "En juego"),
    }
}

fn row(
    id: String,
    name: String,
    color: u32,
    state: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    h_flex()
        .id(SharedString::from(id))
        .flex_none()
        .gap(px(10.))
        .px(px(10.))
        .py_2()
        .rounded(px(9.))
        .cursor_pointer()
        .when(active, |row| row.bg(rgb(RAISED)))
        .hover(|row| row.bg(rgb(RAISED)))
        .child(dot(color))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .when(active, |name| name.font_semibold())
                        .child(name),
                )
                .child(caption(state).truncate()),
        )
}
