//! The Combate and Buffs tabs. Each panel is drawn in its own file.

mod autobuff;
mod autopot;
mod permission;
mod scanner;
mod spammer;

use gpui_kit::base::TestSupportExt;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api::CombatTool;
use ro_launcher_app::models::memory::MemoryAccess;
use ro_launcher_app::models::server::ServerConfig;

use super::caption;
use super::controls::{Dial, Draft};
use super::motion::{appear, toward};
use crate::launcher::{Activity, Launcher};
use crate::theme::*;
use autobuff::RuleDrafts;
use scanner::{Process, Scanner};

/// Width of a tab.
const TAB: f32 = 117.;

pub struct CombatView {
    launcher: Entity<Launcher>,
    buffs: bool,
    /// Fields of the selected server. Another server gets new ones, so a half-typed value can
    /// never land on the wrong server.
    fields: Option<Fields>,
    scanner: Option<Entity<Scanner>>,
    presets_open: bool,
    /// The parts that are set once and then left alone.
    autopot_open: bool,
    spammer_open: bool,
    /// The commands for the permissions were just copied.
    copied: bool,
}

struct Fields {
    server: String,
    hp_percent: Entity<Draft>,
    sp_percent: Entity<Draft>,
    reading: Entity<Dial>,
    delay: Entity<Dial>,
    gear_delay: Entity<Dial>,
    rules: Vec<RuleDrafts>,
}

impl CombatView {
    pub fn new(launcher: Entity<Launcher>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.observe_in(&launcher, window, |this, _, window, cx| {
            this.sync(window, cx);
            cx.notify();
        })
        .detach();
        Self {
            launcher,
            buffs: false,
            fields: None,
            scanner: None,
            presets_open: false,
            autopot_open: false,
            spammer_open: false,
            copied: false,
        }
    }

    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(scanner) = &self.scanner {
            let launcher = self.launcher.read(cx);
            let process = launcher.playing().and_then(Process::of);
            // Addresses found in one process say nothing about the next, and a tool that is reading
            // already chose its own.
            if process.as_ref() != Some(&scanner.read(cx).process) || launcher.combat.reads_memory()
            {
                self.close_scanner(cx);
            }
        }
        let Some(server) = self.launcher.read(cx).selected_server().cloned() else {
            self.leave(window, cx);
            return;
        };
        if self.fields.as_ref().map(|fields| &fields.server) != Some(&server.id) {
            self.leave(window, cx);
            self.fields = Some(self.fields_for(&server, window, cx));
            self.presets_open = false;
        }
        // Still open after the first one is added: the next one is probably there too.
        self.presets_open |= server.autobuff.rules.is_empty();
        let Some(fields) = &mut self.fields else {
            return;
        };
        let percent = |draft: &Entity<Draft>, value: u32, window: &mut Window, cx: &mut App| {
            draft.update(cx, |draft, cx| draft.show(value.to_string(), window, cx));
        };
        percent(&fields.hp_percent, server.autopot.hp_percent, window, cx);
        percent(&fields.sp_percent, server.autopot.sp_percent, window, cx);
        let dial = |dial: &Entity<Dial>, value: u64, window: &mut Window, cx: &mut App| {
            dial.update(cx, |dial, cx| dial.show(value, window, cx));
        };
        dial(&fields.reading, server.autopot.delay_ms, window, cx);
        dial(&fields.delay, server.spammer.delay_ms, window, cx);
        let gear_delay = server.spammer.gear_switch.switch_delay_ms;
        dial(&fields.gear_delay, gear_delay, window, cx);
        autobuff::sync_rules(&self.launcher, &server, &mut fields.rules, window, cx);
    }

    /// Commits what was being typed to the server it was typed for.
    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_scanner(cx);
        let Some(fields) = self.fields.take() else {
            return;
        };
        let rules = fields.rules.iter().flat_map(RuleDrafts::all);
        for draft in [&fields.hp_percent, &fields.sp_percent]
            .into_iter()
            .chain(rules)
        {
            draft.update(cx, |draft, cx| draft.finish(window, cx));
        }
    }

    fn fields_for(
        &self,
        server: &ServerConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Fields {
        let percent = |set: fn(&mut ServerConfig, u32)| {
            let commit = self.commit(&server.id);
            move |text: String, cx: &mut App| {
                if let Ok(value) = text.trim().parse::<u32>() {
                    commit(cx, Box::new(move |server| set(server, value.clamp(1, 99))));
                }
            }
        };
        let dial = |set: fn(&mut ServerConfig, u64)| {
            let commit = self.commit(&server.id);
            move |value: u64, cx: &mut App| commit(cx, Box::new(move |server| set(server, value)))
        };
        let autopot = &server.autopot;
        let spammer = &server.spammer;
        Fields {
            server: server.id.clone(),
            hp_percent: Draft::new(
                autopot.hp_percent.to_string(),
                percent(|server, value| server.autopot.hp_percent = value),
                window,
                cx,
            ),
            sp_percent: Draft::new(
                autopot.sp_percent.to_string(),
                percent(|server, value| server.autopot.sp_percent = value),
                window,
                cx,
            ),
            reading: Dial::new(
                autopot.delay_ms,
                (10, 200),
                dial(|server, value| server.autopot.delay_ms = value),
                cx,
            ),
            delay: Dial::new(
                spammer.delay_ms,
                (16, 50),
                dial(|server, value| server.spammer.delay_ms = value),
                cx,
            ),
            gear_delay: Dial::new(
                spammer.gear_switch.switch_delay_ms,
                (10, 300),
                dial(|server, value| server.spammer.gear_switch.switch_delay_ms = value),
                cx,
            ),
            rules: Vec::new(),
        }
    }

    /// Edits the server this was made for, whatever is selected by the time it runs.
    fn commit(&self, server: &str) -> impl Fn(&mut App, Edit) + Clone + 'static {
        commit_to(&self.launcher, server)
    }

    /// Why a tool cannot be used right now, or `None` if it can.
    fn unavailable(&self, tool: CombatTool, cx: &App) -> Option<&'static str> {
        let launcher = self.launcher.read(cx);
        if launcher.selected.is_none() {
            Some("Selecciona un servidor")
        } else if launcher.playing().is_some() {
            // One that is already on shows what it is doing.
            let waits = !launcher.permitted(tool) && !launcher.combat.switch(tool).on;
            waits.then_some("Falta un permiso")
        } else if launcher.clients.len() > 1 {
            Some("No disponible con varios clientes")
        } else if launcher.activity == Activity::Launching {
            Some("Iniciando juego...")
        } else if let Some(client) = launcher.clients.first()
            && Some(&client.server_id) != launcher.selected.as_ref()
        {
            Some("Hay otro servidor en juego")
        } else if !launcher.permitted(tool) {
            Some("Falta un permiso")
        } else {
            Some("Se activa al abrir el juego")
        }
    }

    /// Name, state and on/off switch shared by the three tools.
    fn header(
        &self,
        tool: CombatTool,
        state: impl Into<SharedString>,
        lit: bool,
        usable: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let switch = self.launcher.read(cx).combat.switch(tool);
        let playing = self.launcher.read(cx).playing().is_some();
        let (on, busy) = (switch.on && playing, switch.busy);
        // Asked for, not done yet.
        let (state, lit) = match (busy, on) {
            (true, true) => ("Activando...".into(), false),
            (true, false) => ("Desactivando...".into(), false),
            _ => (state.into(), lit),
        };
        let usable = usable && self.launcher.read(cx).permitted(tool);
        let launcher = self.launcher.clone();
        let name = match tool {
            CombatTool::Autopot => "AutoPot",
            CombatTool::Autobuff => "AutoBuff",
            CombatTool::Spammer => "Spammer",
        };
        h_flex()
            .gap_3()
            .items_start()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(px(15.)).font_semibold().child(name))
                    .child(
                        caption(state)
                            .truncate()
                            .when(lit, |state| state.text_color(rgb(OK))),
                    ),
            )
            .child(
                Switch::new(("tool", tool as usize))
                    .accessibility_label(name)
                    .checked(on)
                    .color(rgb(OK))
                    // Whatever is on can always be turned off.
                    .disabled(busy || (!usable && !on))
                    .on_change(move |on, _, cx| {
                        let on = *on;
                        launcher.update(cx, |launcher, cx| launcher.switch_tool(tool, on, cx));
                    }),
            )
    }

    /// The last error of a tool, from its switch or from the tool itself.
    fn tool_error(&self, tool: CombatTool, cx: &App) -> Option<String> {
        let launcher = self.launcher.read(cx);
        launcher.playing()?;
        let combat = &launcher.combat;
        let reported = match tool {
            CombatTool::Autopot => &combat.autopot.error,
            CombatTool::Autobuff => &combat.autobuff.error,
            CombatTool::Spammer => &combat.spammer.error,
        };
        combat.switch(tool).error.clone().or(reported.clone())
    }

    fn close_scanner(&mut self, cx: &mut Context<Self>) {
        if let Some(scanner) = self.scanner.take() {
            scanner.update(cx, |scanner, _| scanner.cancel());
            cx.notify();
        }
    }
}

type Edit = Box<dyn FnOnce(&mut ServerConfig)>;

fn commit_to(launcher: &Entity<Launcher>, server: &str) -> impl Fn(&mut App, Edit) + Clone + use<> {
    let (launcher, id) = (launcher.clone(), server.to_string());
    move |cx, edit| launcher.update(cx, |launcher, cx| launcher.edit_server(&id, edit, cx))
}

/// Whether the tools can read the game's memory, with what to do when they cannot.
fn memory_problem(access: Option<MemoryAccess>) -> Option<&'static str> {
    Some(match access? {
        MemoryAccess::ProcessVmReadv | MemoryAccess::ProcMem => return None,
        MemoryAccess::NoReadableWritableRegion => {
            "El cliente todavía no tiene memoria que se pueda leer."
        }
        MemoryAccess::OutsideSupervisor => {
            "El juego no se abrió desde aquí. Cierra las instancias antiguas y ábrelo desde RO-Launcher."
        }
        MemoryAccess::YamaDenied => {
            "El sistema no dio permiso para leer el juego. Cierra las instancias antiguas y ábrelo desde RO-Launcher."
        }
        MemoryAccess::ProcessExitedOrReused => "El proceso del juego ya no existe.",
        MemoryAccess::BackendError => "La lectura de memoria no está disponible.",
    })
}

/// The line that opens what is set once and then left alone. It says what is on in there.
fn more(button: Button, on: &[&str]) -> Div {
    h_flex()
        .pt_2()
        .border_t_1()
        .border_color(rgb(LINE_SOFT))
        // Its text lines up with the rest, not its invisible edge.
        .child(button.ml(px(-8.)))
        .child(
            note(OK, on.join(" · "))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right(),
        )
}

/// A choice in one line: what it is, what it does and its switch.
fn option(
    id: &'static str,
    title: &'static str,
    text: &'static str,
    on: bool,
    disabled: bool,
    change: impl Fn(bool, &mut App) + 'static,
) -> Div {
    h_flex()
        .gap_3()
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(title)
                .child(caption(text)),
        )
        .child(
            Switch::new(id)
                .accessibility_label(title)
                .checked(on)
                .color(rgb(OK))
                .disabled(disabled)
                .on_change(move |on, _, cx| change(*on, cx)),
        )
}

fn note(color: u32, text: impl Into<SharedString>) -> Div {
    caption(text).text_color(rgb(color))
}

impl Render for CombatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let side = toward("combat-tab", self.buffs, window, cx);
        let tab = |id, label, buffs: bool| {
            let active = self.buffs == buffs;
            Button::new(id)
                .small()
                .h(px(28.))
                .w(px(TAB))
                .ghost()
                .label(label)
                .toggled(active)
                .bg(transparent_black())
                .text_color(rgb(if active { INK } else { MUTED }))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.buffs = buffs;
                    cx.notify();
                }))
        };
        let tabs = h_flex()
            .id("combat-tabs")
            .test_support()
            .relative()
            .w(px(TAB * 2. + 6.))
            .p(px(3.))
            .rounded(px(11.))
            .bg(rgb(PANEL))
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3. + TAB * side))
                    .w(px(TAB))
                    .h(px(28.))
                    .rounded(px(9.))
                    .bg(rgb(LINE)),
            )
            .child(tab("combat", "Combate", false))
            .child(tab("buffs", "Buffs", true));
        let body = match self.launcher.read(cx).selected_server().cloned() {
            None => appear("no-tools", div()).into_any_element(),
            Some(server) if self.buffs => {
                let panel = self.render_autobuff(&server, window, cx);
                appear("buffs-body", panel).into_any_element()
            }
            Some(server) => {
                let panels = h_flex()
                    .gap_3()
                    .items_stretch()
                    .child(
                        self.render_autopot(&server, window, cx)
                            .id("autopot")
                            .test_support()
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        self.render_spammer(&server, window, cx)
                            .id("spammer")
                            .test_support()
                            .flex_1()
                            .min_w_0(),
                    );
                appear("combat-body", panels).into_any_element()
            }
        };
        let permission = self.render_permission(cx);
        v_flex()
            .gap_3()
            .child(tabs)
            .children(permission)
            .child(body)
    }
}
