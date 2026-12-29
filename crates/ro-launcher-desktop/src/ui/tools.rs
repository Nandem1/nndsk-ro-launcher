//! What comes with the selected client: its setup program, its patcher and dgVoodoo.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::{ServerToolsStatus, ToolInfo};
use ro_launcher_app::models::tool_kind::ToolKind;

use super::controls::confirm;
use super::{caption, details_button, dot, panel};
use crate::launcher::{Environment, Launcher};
use crate::theme::*;

pub struct ToolsView {
    launcher: Entity<Launcher>,
    /// The server files the current answer is about.
    subject: Option<ServerConfig>,
    status: Option<ServerToolsStatus>,
    error: Option<String>,
    busy: bool,
    details: bool,
    /// Latest request; an answer about an earlier server is ignored.
    request: u64,
}

#[derive(Clone, Copy)]
enum Change {
    Install,
    Uninstall,
}

/// Whether what was found for one still describes the other. The name helps to find the patcher.
fn same_client(a: &ServerConfig, b: &ServerConfig) -> bool {
    a.id == b.id
        && a.name == b.name
        && a.executable_path == b.executable_path
        && a.patcher_path == b.patcher_path
        && a.launch.strategy == b.launch.strategy
        && a.launch.require_webview2 == b.launch.require_webview2
}

impl ToolsView {
    pub fn new(launcher: Entity<Launcher>, cx: &mut Context<Self>) -> Self {
        cx.observe(&launcher, |this, _, cx| {
            let selected = this.launcher.read(cx).selected_server();
            let same = match (selected, &this.subject) {
                (Some(new), Some(old)) => same_client(new, old),
                (None, None) => true,
                _ => false,
            };
            if !same {
                this.subject = selected.cloned();
                this.status = None;
                this.scan(cx);
            }
            cx.notify();
        })
        .detach();
        Self {
            launcher,
            subject: None,
            status: None,
            error: None,
            busy: false,
            details: false,
            request: 0,
        }
    }

    fn scan(&mut self, cx: &mut Context<Self>) {
        let Some(server) = self.subject.clone() else {
            self.request += 1;
            self.busy = false;
            self.error = None;
            return;
        };
        let backend = self.launcher.read(cx).backend.clone();
        let answer =
            backend.run(|_, host| async move { api::scan_server_tools(host, server).await });
        self.wait(answer, cx);
    }

    fn change(&mut self, change: Change, cx: &mut Context<Self>) {
        let Some(server) = self.subject.clone().filter(|_| !self.busy) else {
            return;
        };
        let backend = self.launcher.read(cx).backend.clone();
        let changed = server.id.clone();
        let answer = backend.run(move |_, host| async move {
            match change {
                Change::Install => api::install_dgvoodoo(host, server).await.map(|_| ()),
                Change::Uninstall => api::uninstall_dgvoodoo(host, server).await.map(|_| ()),
            }
        });
        // Overtakes any search on its way: it may have read the folder half changed.
        self.request += 1;
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                // Whatever is selected by now may share that folder.
                this.scan(cx);
                if this.subject.as_ref().map(|server| &server.id) == Some(&changed) {
                    this.error = result.err();
                } else if let Err(error) = result {
                    this.launcher
                        .update(cx, |launcher, _| launcher.log(format!("dgVoodoo: {error}")));
                }
            })
        })
        .detach();
    }

    fn wait(
        &mut self,
        answer: impl Future<Output = Result<ServerToolsStatus, String>> + 'static,
        cx: &mut Context<Self>,
    ) {
        self.request += 1;
        let request = self.request;
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                if request != this.request {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(status) => this.status = Some(status),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            })
        })
        .detach();
    }

    fn open(&mut self, tool: ToolKind, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        let Some(settings) = &launcher.settings else {
            return;
        };
        let runner = Some(settings.default_runner.clone());
        let Some(server) = launcher.selected_server().cloned() else {
            return;
        };
        let answer = launcher.backend.run(move |app, host| async move {
            api::launch_server_tool(host, &app, server, tool, runner).await
        });
        self.request += 1;
        let request = self.request;
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = answer.await;
            this.update(cx, |this, cx| {
                if request == this.request {
                    this.busy = false;
                    this.error = result.err();
                    cx.notify();
                }
            })
        })
        .detach();
    }

    fn install(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let guarded = self.status.as_ref().is_some_and(|status| {
            status.diagnostics.gepard_present || status.diagnostics.gameguard_present
        });
        if !guarded {
            self.change(Change::Install, cx);
            return;
        }
        self.confirm_change(
            Change::Install,
            "Este cliente tiene anti-cheat",
            "Que dgVoodoo funcione depende de la versión y de las reglas del servidor. Sigue sólo si su administrador lo permite.",
            "Instalar",
            window,
            cx,
        );
    }

    fn uninstall(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_change(
            Change::Uninstall,
            "¿Quitar dgVoodoo de esta carpeta?",
            "Sólo se quitan sus archivos sin modificar. Tu configuración editada se conserva y los originales se restauran.",
            "Quitar",
            window,
            cx,
        );
    }

    /// The answer only counts for the server the question was about.
    fn confirm_change(
        &mut self,
        change: Change,
        question: &str,
        detail: &str,
        action: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = self.subject.as_ref().map(|server| server.id.clone());
        confirm(
            question,
            detail,
            action,
            window,
            cx,
            move |this: &mut Self, cx| {
                if this.subject.as_ref().map(|server| &server.id) == asked.as_ref() {
                    this.change(change, cx);
                }
            },
        );
    }
}

impl Render for ToolsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = matches!(
            &self.launcher.read(cx).environment,
            Environment::Known(status) if status.ready_to_launch
        );
        let busy = self.busy;
        let panel = panel("Herramientas").when_some(self.error.clone(), |panel, error| {
            panel.child(caption(error).text_color(rgb(BAD)))
        });
        let Some(status) = &self.status else {
            return panel.child(caption(if busy {
                "Buscando..."
            } else if self.subject.is_none() {
                "Elige un servidor para ver sus herramientas."
            } else {
                "Sin información de este cliente."
            }));
        };
        let program = |id, name, tool: &ToolInfo, kind, cx: &mut Context<Self>| {
            card(name, tool.found, tool_detail(tool)).when(tool.found, |card| {
                card.child(
                    Button::new(id)
                        .small()
                        .label("Abrir")
                        .disabled(busy || !ready)
                        .on_click(cx.listener(move |this, _, _, cx| this.open(kind, cx))),
                )
            })
        };
        let dg = &status.dgvoodoo;
        let installs = dg.needs_install && dg.can_auto_install;
        let dgvoodoo = card(
            "dgVoodoo",
            dg.configured,
            if dg.configured { "Configurado" } else { "—" }.into(),
        )
        .when(installs, |card| {
            let label = if dg.can_uninstall {
                "Reparar"
            } else {
                "Instalar"
            };
            card.child(
                Button::new("dgvoodoo-install")
                    .small()
                    .label(label)
                    .disabled(busy)
                    .on_click(cx.listener(Self::install)),
            )
        })
        .when(!installs && dg.cpl.found, |card| {
            card.child(
                Button::new("dgvoodoo-open")
                    .small()
                    .label("Configurar")
                    .disabled(busy || !ready)
                    .on_click(cx.listener(|this, _, _, cx| this.open(ToolKind::DgVoodoo, cx))),
            )
        })
        .when(dg.can_uninstall, |card| {
            card.child(
                Button::new("dgvoodoo-remove")
                    .small()
                    .ghost()
                    .label("Quitar")
                    .disabled(busy)
                    .on_click(cx.listener(Self::uninstall)),
            )
        });
        let diagnostics = &status.diagnostics;
        let client = [diagnostics.architecture.clone()]
            .into_iter()
            .flatten()
            .chain(diagnostics.graphics_apis.iter().cloned())
            .collect::<Vec<_>>()
            .join(" · ");
        let open = self.details;
        let notes = diagnostics.warnings.iter().chain(&dg.issues).cloned();
        let row = h_flex()
            .gap_3()
            .child(program(
                "open-setup",
                "OpenSetup",
                &status.open_setup,
                ToolKind::OpenSetup,
                cx,
            ))
            .child(program(
                "open-patcher",
                "Patcher",
                &status.patcher,
                ToolKind::Patcher,
                cx,
            ))
            .child(dgvoodoo)
            .child(
                details_button("tools-details", open).on_click(cx.listener(|this, _, _, cx| {
                    this.details = !this.details;
                    cx.notify();
                })),
            )
            .child(
                Button::new("tools-scan")
                    .xsmall()
                    .ghost()
                    .icon(IconName::RefreshCw)
                    .tooltip("Volver a buscar")
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, _, cx| this.scan(cx))),
            );
        panel
            .child(row)
            .when(open && !client.is_empty(), |panel| {
                panel.child(caption(format!("Cliente {client}")).font_family(MONO))
            })
            .children(
                notes
                    .filter(|_| open)
                    .map(|note| caption(note).text_color(rgb(WARN))),
            )
    }
}

fn tool_detail(tool: &ToolInfo) -> SharedString {
    match &tool.label {
        Some(label) => label.clone().into(),
        None if tool.found => "Disponible".into(),
        None => "—".into(),
    }
}

fn card(name: &'static str, ok: bool, detail: SharedString) -> Div {
    h_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(dot(if ok { OK } else { OUTLINE }))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().text_size(px(12.)).child(name))
                .child(caption(detail).truncate()),
        )
}
