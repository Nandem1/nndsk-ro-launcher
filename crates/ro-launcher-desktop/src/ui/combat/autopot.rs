use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api::CombatTool;
use ro_launcher_app::models::memory::ProfileMemory;
use ro_launcher_app::models::server::ServerConfig;
use ro_tools_core::spammer::keys::SPAMMER_KEY_LABELS;

use super::scanner::{Process, Scanner};
use super::{CombatView, memory_problem, note};
use crate::theme::*;
use crate::ui::controls::{Dial, Draft, key_options, picker};
use crate::ui::{caption, panel};

const DETECTED: &str = "Detectado";

impl CombatView {
    pub(super) fn render_autopot(&self, server: &ServerConfig, cx: &mut Context<Self>) -> Div {
        let panel = panel("AutoPot");
        if let Some(scanner) = &self.scanner {
            return panel.child(scanner.clone());
        }
        let Some(fields) = &self.fields else {
            return panel;
        };
        let config = &server.autopot;
        let launcher = self.launcher.read(cx);
        let status = launcher.combat.autopot.clone();
        let switch = launcher.combat.switch(CombatTool::Autopot).clone();
        let playing = launcher.playing().is_some();
        // Both tools read the game through this profile, chosen when they start.
        let reading = playing && (switch.on || launcher.combat.switch(CombatTool::Autobuff).on);
        let access = status
            .memory_access
            .or_else(|| launcher.playing().and_then(|client| client.memory_access));
        let readable = access.is_some_and(|access| access.usable());
        let named = playing && !status.character_name.is_empty();
        let headline = if named {
            status.character_name.clone()
        } else {
            server.name.clone()
        };
        let detail =
            self.unavailable(cx)
                .unwrap_or(if status.active { "Activo" } else { "Inactivo" });
        let shown = playing && (status.active || switch.on);
        let bad_profile = switch.on
            && matches!(
                status.profile_memory,
                Some(ProfileMemory::AddressUnmapped | ProfileMemory::InvalidRead)
            );
        let commit = self.commit(&server.id);
        let proactive = commit.clone();
        panel
            .child(self.header(
                CombatTool::Autopot,
                headline,
                detail,
                named,
                playing && readable,
                cx,
            ))
            .child(gauge("HP", BAD, shown, status.cur_hp, status.max_hp))
            .child(gauge("SP", INFO, shown, status.cur_sp, status.max_sp))
            .child(
                h_flex()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(px(12.)).child("Modo proactivo"))
                            .child(caption(
                                "Envía HP entre recuperaciones para reaccionar antes con latencia alta.",
                            )),
                    )
                    .child(
                        Switch::new("proactive")
                            .accessibility_label("Modo proactivo")
                            .checked(config.proactive_mode)
                            .color(rgb(OK))
                            .disabled(switch.busy)
                            .on_change(move |on, _, cx| {
                                let on = *on;
                                proactive(
                                    cx,
                                    Box::new(move |server| server.autopot.proactive_mode = on),
                                );
                            }),
                    ),
            )
            .child(Dial::row(&fields.reading, "Lectura", switch.busy, cx))
            .child(self.render_profile(server, playing, reading, cx))
            .child(
                h_flex()
                    .gap_3()
                    .child(threshold(
                        "HP",
                        &config.hp_key,
                        &fields.hp_percent,
                        switch.busy,
                        {
                            let commit = commit.clone();
                            move |key, cx| {
                                let key = key.to_string();
                                commit(cx, Box::new(move |server| server.autopot.hp_key = key));
                            }
                        },
                        cx,
                    ))
                    .child(threshold(
                        "SP",
                        &config.sp_key,
                        &fields.sp_percent,
                        switch.busy,
                        move |key, cx| {
                            let key = key.to_string();
                            commit(cx, Box::new(move |server| server.autopot.sp_key = key));
                        },
                        cx,
                    )),
            )
            .map(|panel| {
                if let Some(error) = self.tool_error(CombatTool::Autopot, cx) {
                    panel.child(note(BAD, error))
                } else if let Some(problem) = memory_problem(access).filter(|_| playing) {
                    panel.child(note(WARN, problem))
                } else if bad_profile {
                    panel.child(note(
                        WARN,
                        "La dirección del perfil no sirve para este cliente; usa Encontrar o elige otro perfil.",
                    ))
                } else {
                    panel
                }
            })
    }

    fn render_profile(
        &self,
        server: &ServerConfig,
        playing: bool,
        reading: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let config = &server.autopot;
        let detected = config.hp_base_override.is_some()
            || config.name_address_override.is_some()
            || config.level_address_override.is_some()
            || config.map_address_override.is_some();
        let profiles = &self.launcher.read(cx).combat.profiles;
        let mut options: Vec<(SharedString, String)> = vec![("Auto".into(), String::new())];
        options.extend(
            profiles
                .iter()
                .map(|profile| (profile.label.clone().into(), profile.id.clone())),
        );
        let current: SharedString = if detected {
            let address = config.hp_base_override.as_deref().unwrap_or("nombre");
            format!("{DETECTED} · {address}").into()
        } else {
            let id = config.profile_id.as_deref().unwrap_or_default();
            options
                .iter()
                .find(|(_, value)| value == id)
                .map_or_else(|| id.to_string().into(), |(name, _)| name.clone())
        };
        let commit = self.commit(&server.id);
        h_flex()
            .gap_2()
            .child(caption("Perfil de memoria").flex_1())
            .child(picker(
                "profile",
                current,
                options,
                reading,
                move |id, cx| {
                    let id = Some(id.to_string()).filter(|id| !id.is_empty());
                    commit(
                        cx,
                        Box::new(move |server| {
                            let autopot = &mut server.autopot;
                            autopot.profile_id = id;
                            autopot.hp_base_override = None;
                            autopot.name_address_override = None;
                            autopot.level_address_override = None;
                            autopot.job_level_address_override = None;
                            autopot.map_address_override = None;
                        }),
                    );
                },
            ))
            .child(
                Button::new("scan")
                    .small()
                    .ghost()
                    .label("Encontrar")
                    .disabled(!playing || reading)
                    .on_click(cx.listener(Self::open_scanner)),
            )
    }

    fn open_scanner(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let launcher = self.launcher.read(cx);
        let Some(server) = launcher.selected_server().cloned() else {
            return;
        };
        let Some(process) = launcher.playing().and_then(Process::of) else {
            return;
        };
        let backend = launcher.backend.clone();
        let commit = self.commit(&server.id);
        let scanner = cx.new(|cx| Scanner::new(backend, &server, process, commit, window, cx));
        cx.subscribe(&scanner, |this, _, _: &DismissEvent, cx| {
            this.close_scanner(cx);
        })
        .detach();
        self.scanner = Some(scanner);
        cx.notify();
    }
}

fn gauge(label: &'static str, color: u32, shown: bool, current: u32, max: u32) -> Div {
    let known = shown && max > 0;
    let percent = if known {
        (current as f32 / max as f32 * 100.).min(100.)
    } else {
        0.
    };
    let text = if known {
        format!("{current} / {max} ({percent:.0}%)")
    } else {
        "— / —".into()
    };
    v_flex()
        .gap_1()
        .child(
            h_flex()
                .justify_between()
                .child(caption(label))
                .child(caption(text).font_family(MONO)),
        )
        .child(
            div()
                .h(px(6.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(RAISED))
                .child(
                    div()
                        .h_full()
                        .w(relative(percent / 100.))
                        .rounded_full()
                        .bg(rgb(color)),
                ),
        )
}

fn threshold(
    label: &'static str,
    key: &str,
    percent: &Entity<Draft>,
    disabled: bool,
    pick: impl Fn(&str, &mut App) + 'static,
    cx: &App,
) -> Div {
    // Potions can sit on the function and number rows only.
    let keys = SPAMMER_KEY_LABELS[..19].iter().copied();
    v_flex().flex_1().gap_1().child(caption(label)).child(
        h_flex()
            .gap_2()
            .child(picker(
                SharedString::from(format!("key-{label}")),
                key.to_string(),
                key_options(keys),
                disabled,
                pick,
            ))
            .child(div().w(px(56.)).child(Draft::field(
                percent,
                format!("% de {label}"),
                disabled,
                cx,
            )))
            .child(caption("%")),
    )
}
