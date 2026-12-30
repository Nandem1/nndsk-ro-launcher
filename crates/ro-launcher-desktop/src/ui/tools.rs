//! What comes with the selected client: its setup program, its patcher and dgVoodoo.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::{Disableable, Icon, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::server_tools::{DgVoodooStatus, ServerToolsStatus, ToolInfo};
use ro_launcher_app::models::tool_kind::ToolKind;

use super::controls::confirm;
use super::loading::loading_buttons;
use super::motion::unfold;
use super::{action, caption, disclosure, notice};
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
                this.details = false;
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

    fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = matches!(
            &self.launcher.read(cx).environment,
            Environment::Known(status) if status.ready_to_launch
        );
        let busy = self.busy;
        // Below the buttons, which stay where they are.
        let error = self.error.clone().map(|error| {
            div()
                .pt_3()
                .child(notice(BAD).child(div().flex_1().min_w_0().child(error)))
        });
        let area = v_flex();
        let rescan = Button::new("tools-scan")
            .small()
            .ghost()
            .icon(IconName::RefreshCw)
            .tooltip("Volver a buscar herramientas")
            .disabled(busy)
            .on_click(cx.listener(|this, _, _, cx| this.scan(cx)));
        let Some(status) = &self.status else {
            if busy {
                return area.child(loading_buttons()).children(error);
            }
            return area
                .child(
                    h_flex()
                        .h(px(32.))
                        .child(caption("Sin información de este cliente.").flex_1())
                        .child(rescan),
                )
                .children(error);
        };
        let program = |id, label, tool: &ToolInfo, kind, cx: &mut Context<Self>| {
            tool.found.then(|| {
                action(id, label)
                    .when_some(tool.label.clone(), |button, file| button.tooltip(file))
                    .disabled(busy || !ready)
                    .on_click(cx.listener(move |this, _, _, cx| this.open(kind, cx)))
            })
        };
        let setup = program(
            "open-setup",
            "Configurar gráficos",
            &status.open_setup,
            ToolKind::OpenSetup,
            cx,
        );
        let patcher = program(
            "open-patcher",
            "Abrir patcher",
            &status.patcher,
            ToolKind::Patcher,
            cx,
        );
        let none = setup.is_none() && patcher.is_none();
        let diagnostics = &status.diagnostics;
        let client = [diagnostics.architecture.clone()]
            .into_iter()
            .flatten()
            .chain(diagnostics.graphics_apis.iter().cloned())
            .collect::<Vec<_>>()
            .join(" · ");
        let notes: Vec<_> = diagnostics
            .warnings
            .iter()
            .chain(&status.dgvoodoo.issues)
            .cloned()
            .collect();
        let open = self.details;
        let row = h_flex()
            .gap_2()
            .children(setup)
            .children(patcher)
            .children(self.render_dgvoodoo(&status.dgvoodoo, ready, cx))
            .when(none, |row| {
                row.child(caption("Este cliente no trae configurador ni patcher."))
            })
            .child(caption(client).flex_1().min_w_0().truncate().text_right())
            .when(!notes.is_empty(), |row| {
                let label = format!("Avisos del cliente ({})", notes.len());
                row.child(
                    disclosure("tools-details", open, label).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.details = !this.details;
                            cx.notify();
                        },
                    )),
                )
            })
            .child(rescan);
        let id = self.subject.as_ref().map(|server| server.id.as_str());
        let id = format!("notes-{}", id.unwrap_or_default());
        let notes = (!notes.is_empty())
            .then(|| {
                unfold(id, open, window, cx, |_| {
                    div().pt_3().child(
                        notice(WARN)
                            .items_start()
                            .child(v_flex().flex_1().min_w_0().gap_1().children(notes)),
                    )
                })
            })
            .flatten();
        area.child(row).children(error).children(notes)
    }
}

impl ToolsView {
    /// One button with what can be done with dgVoodoo in this folder, or nothing if nothing can.
    fn render_dgvoodoo(
        &self,
        dg: &DgVoodooStatus,
        ready: bool,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let installs = dg.needs_install && dg.can_auto_install;
        let opens = !installs && dg.cpl.found;
        let removes = dg.can_uninstall;
        if !installs && !opens && !removes {
            return None;
        }
        let this = cx.weak_entity();
        Some(
            action("dgvoodoo", "dgVoodoo")
                .icon(dgvoodoo_icon(dg.configured))
                .tooltip(if dg.configured {
                    "Convierte los gráficos antiguos del juego. Está instalado."
                } else {
                    "Convierte los gráficos antiguos del juego. No está instalado."
                })
                .dropdown_caret(true)
                .disabled(self.busy)
                .dropdown_menu(move |menu, _, _| {
                    let item = |label: &'static str, run: MenuAction| {
                        let this = this.clone();
                        PopupMenuItem::new(label).on_click(move |_, window, cx| {
                            this.update(cx, |this, cx| run(this, window, cx)).ok();
                        })
                    };
                    menu.when(installs, |menu| {
                        let label = if removes { "Reparar" } else { "Instalar" };
                        menu.item(item(label, Self::install))
                    })
                    .when(opens, |menu| {
                        menu.item(
                            item("Configurar", |this, _, cx| {
                                this.open(ToolKind::DgVoodoo, cx)
                            })
                            .disabled(!ready),
                        )
                    })
                    .when(removes, |menu| {
                        menu.item(item("Quitar...", Self::uninstall).danger())
                    })
                }),
        )
    }
}

type MenuAction = fn(&mut ToolsView, &mut Window, &mut Context<ToolsView>);

fn dgvoodoo_icon(configured: bool) -> Icon {
    let (icon, color) = if configured {
        (IconName::Check, OK)
    } else {
        (IconName::Plus, MUTED)
    };
    Icon::new(icon).text_color(rgb(color))
}
