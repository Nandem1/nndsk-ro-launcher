use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api::CombatTool;
use ro_launcher_app::models::server::ServerConfig;
use ro_tools_core::SpammerConfig;
use ro_tools_core::spammer::config::GearSwitchRule;
use ro_tools_core::spammer::keys::SPAMMER_KEY_LABELS;

use super::{CombatView, note};
use crate::theme::*;
use crate::ui::controls::{Dial, key_cap, key_options, picker};
use crate::ui::{caption, panel};

/// F keys, numbers and the three letter rows, as they sit on a keyboard.
const ROWS: [(std::ops::Range<usize>, f32); 5] = [
    (0..9, 0.),
    (9..19, 0.),
    (19..29, 0.),
    (29..38, 0.05),
    (38..45, 0.15),
];

impl CombatView {
    pub(super) fn render_spammer(&self, server: &ServerConfig, cx: &mut Context<Self>) -> Div {
        let panel = panel("Spammer");
        let Some(fields) = &self.fields else {
            return panel;
        };
        let config = &server.spammer;
        let launcher = self.launcher.read(cx);
        let status = launcher.combat.spammer.clone();
        let busy = launcher.combat.switch(CombatTool::Spammer).busy;
        let playing = launcher.playing().is_some();
        let armed = playing && status.armed;
        let headline = if armed && status.spamming && !status.key.is_empty() {
            let shift = if status.shift_active { "Shift + " } else { "" };
            format!(
                "{} ciclos · {shift}{} + click",
                status.cycle_count, status.key
            )
        } else if armed {
            format!("En espera · {}", config.keys.join(" · "))
        } else {
            "Inactivo".into()
        };
        let detail = self.unavailable(cx).unwrap_or(if config.keys.is_empty() {
            "Selecciona al menos una tecla"
        } else if status.spamming {
            "Repitiendo..."
        } else {
            "Mantén una tecla configurada en el juego"
        });
        panel
            .child(self.header(
                CombatTool::Spammer,
                headline,
                detail,
                status.spamming,
                playing && !config.keys.is_empty(),
                cx,
            ))
            .child(self.render_keyboard(server, busy))
            .child(caption("Skill en barra + target con click izquierdo"))
            .child(Dial::row(&fields.delay, "Delay", busy, cx))
            .child(self.render_shift(server, busy, status.shift_active, cx))
            .child(self.render_gear(server, busy, status.gear_mode.as_deref(), cx))
            .when_some(self.tool_error(CombatTool::Spammer, cx), |panel, error| {
                panel.child(note(BAD, error))
            })
    }

    fn render_keyboard(&self, server: &ServerConfig, busy: bool) -> Div {
        v_flex().gap_1().children(ROWS.map(|(range, inset)| {
            h_flex()
                .gap_1()
                .px(relative(inset))
                .children(SPAMMER_KEY_LABELS[range].iter().map(|&key| {
                    let commit = self.commit(&server.id);
                    let active = server.spammer.keys.iter().any(|used| used == key);
                    key_cap(key, key, active, busy, move |cx| {
                        commit(
                            cx,
                            Box::new(move |server| toggle_key(&mut server.spammer, key)),
                        );
                    })
                    .flex_1()
                    .px_0()
                }))
        }))
    }

    fn render_shift(
        &self,
        server: &ServerConfig,
        busy: bool,
        holding: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let shift = &server.spammer.shift_mode;
        let keys = &server.spammer.keys;
        let state = shift
            .enabled
            .then_some(if holding { "SHIFT" } else { "activo" });
        let open = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.shift_open = !this.shift_open;
            cx.notify();
        });
        let section = section(
            "shift",
            "Sharp Shooting / Focused Arrow Strike",
            state,
            self.shift_open,
            open,
        );
        if !self.shift_open {
            return section;
        }
        let commit = self.commit(&server.id);
        section
            .child(option(
                "shift-on",
                "Mantiene Shift durante skill + click. AutoPot usa Shift con sus teclas mientras esté activo.",
                shift.enabled,
                busy || keys.is_empty(),
                move |on, cx| {
                    commit(cx, Box::new(move |server| set_shift(&mut server.spammer, on)));
                },
            ))
            .when(shift.enabled, |section| {
                section.child(h_flex().gap_1().flex_wrap().children(keys.iter().map(|key| {
                    let commit = self.commit(&server.id);
                    let active = shift.trigger_keys.contains(key);
                    let id = SharedString::from(format!("shift-{key}"));
                    let toggled = key.clone();
                    key_cap(id, key.clone(), active, busy, move |cx| {
                        let key = toggled.clone();
                        commit(
                            cx,
                            Box::new(move |server| {
                                toggle(&mut server.spammer.shift_mode.trigger_keys, &key);
                                server.spammer = server.spammer.normalized();
                            }),
                        );
                    })
                })))
            })
    }

    fn render_gear(
        &self,
        server: &ServerConfig,
        busy: bool,
        mode: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let gear = &server.spammer.gear_switch;
        let state = gear.enabled.then_some(match mode {
            Some("atk") => "ATK",
            Some("def") => "DEF",
            _ => "activo",
        });
        let open = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.gear_open = !this.gear_open;
            cx.notify();
        });
        let section = section(
            "gear",
            "Cambio de equipo ATK / DEF",
            state,
            self.gear_open,
            open,
        );
        let Some(fields) = self.fields.as_ref().filter(|_| self.gear_open) else {
            return section;
        };
        let commit = self.commit(&server.id);
        let section = section.child(option(
            "gear-on",
            "Al mantener la tecla del spammer equipa ATK; al soltarla, DEF.",
            gear.enabled,
            busy,
            move |on, cx| {
                commit(
                    cx,
                    Box::new(move |server| server.spammer.gear_switch.enabled = on),
                );
            },
        ));
        if !gear.enabled {
            return section;
        }
        let free = server
            .spammer
            .keys
            .iter()
            .filter(|key| gear.rule_for(key).is_none())
            .map(String::as_str);
        let commit = self.commit(&server.id);
        section
            .child(picker(
                "gear-add",
                "Agregar tecla",
                key_options(free),
                busy,
                move |key, cx| {
                    let rule = GearSwitchRule {
                        trigger: key.into(),
                        atk_keys: Vec::new(),
                        def_keys: Vec::new(),
                    };
                    commit(
                        cx,
                        Box::new(move |server| server.spammer.gear_switch.rules.push(rule)),
                    );
                },
            ))
            .children(
                gear.rules
                    .iter()
                    .map(|rule| self.render_gear_rule(server, rule, busy)),
            )
            .child(Dial::row(&fields.gear_delay, "Cambio", busy, cx))
    }

    fn render_gear_rule(&self, server: &ServerConfig, rule: &GearSwitchRule, busy: bool) -> Div {
        let remove = self.commit(&server.id);
        let trigger = rule.trigger.clone();
        v_flex()
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .child(caption(format!("Tecla {}", rule.trigger)))
                    .child(
                        Button::new(SharedString::from(format!("gear-remove-{trigger}")))
                            .xsmall()
                            .ghost()
                            .icon(IconName::Close)
                            .tooltip("Quitar")
                            .disabled(busy)
                            .on_click(move |_, _, cx| {
                                let trigger = trigger.clone();
                                remove(
                                    cx,
                                    Box::new(move |server| {
                                        let rules = &mut server.spammer.gear_switch.rules;
                                        rules.retain(|rule| rule.trigger != trigger);
                                    }),
                                );
                            }),
                    ),
            )
            .child(self.render_gear_set(server, rule, true, busy))
            .child(self.render_gear_set(server, rule, false, busy))
    }

    fn render_gear_set(
        &self,
        server: &ServerConfig,
        rule: &GearSwitchRule,
        attack: bool,
        busy: bool,
    ) -> Div {
        let (label, keys) = if attack {
            ("ATK", &rule.atk_keys)
        } else {
            ("DEF", &rule.def_keys)
        };
        let commit = self.commit(&server.id);
        let trigger = rule.trigger.clone();
        let flip = move |key: &str, cx: &mut App| {
            let (trigger, key) = (trigger.clone(), key.to_string());
            commit(
                cx,
                Box::new(move |server| toggle_gear(&mut server.spammer, &trigger, attack, &key)),
            );
        };
        let id = |key: &str| SharedString::from(format!("{label}-{}-{key}", rule.trigger));
        let free = SPAMMER_KEY_LABELS
            .iter()
            .copied()
            .filter(|key| !keys.iter().any(|used| used == key));
        h_flex()
            .gap_1()
            .flex_wrap()
            .child(caption(label).w(px(32.)))
            .children(keys.iter().map(|key| {
                let (flip, used) = (flip.clone(), key.clone());
                key_cap(id(key), key.clone(), true, busy, move |cx| flip(&used, cx))
            }))
            .child(picker(id("add"), "+ tecla", key_options(free), busy, flip))
    }
}

/// A row that opens and closes an optional part of the panel.
fn section(
    id: &'static str,
    title: &'static str,
    state: Option<&'static str>,
    open: bool,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let icon = if open {
        IconName::ChevronUp
    } else {
        IconName::ChevronDown
    };
    v_flex()
        .gap_2()
        .pt_2()
        .border_t_1()
        .border_color(rgb(LINE))
        .child(
            h_flex()
                .gap_2()
                .child(caption(title))
                .when_some(state, |row, state| row.child(note(OK, state)))
                .child(div().flex_1())
                .child(
                    Button::new(id)
                        .xsmall()
                        .ghost()
                        .icon(icon)
                        .accessibility_label(title)
                        .on_click(toggle),
                ),
        )
}

fn option(
    id: &'static str,
    text: &'static str,
    on: bool,
    disabled: bool,
    change: impl Fn(bool, &mut App) + 'static,
) -> Div {
    h_flex()
        .gap_3()
        .child(caption(text).flex_1().min_w_0())
        .child(
            Switch::new(id)
                .accessibility_label(text)
                .checked(on)
                .color(rgb(OK))
                .disabled(disabled)
                .on_change(move |on, _, cx| change(*on, cx)),
        )
}

fn toggle(keys: &mut Vec<String>, key: &str) {
    if keys.iter().any(|used| used == key) {
        keys.retain(|used| used != key);
    } else {
        keys.push(key.into());
    }
}

/// Dropping a key also drops the Shift and gear settings that hung from it.
fn toggle_key(config: &mut SpammerConfig, key: &str) {
    toggle(&mut config.keys, key);
    *config = config.normalized();
}

/// Turning it on without any key chosen starts with the first one, so it does something.
fn set_shift(config: &mut SpammerConfig, on: bool) {
    config.shift_mode.enabled = on;
    if on && config.shift_mode.trigger_keys.is_empty() {
        config.shift_mode.trigger_keys = config.keys.first().cloned().into_iter().collect();
    }
}

fn toggle_gear(config: &mut SpammerConfig, trigger: &str, attack: bool, key: &str) {
    let rules = &mut config.gear_switch.rules;
    if let Some(rule) = rules.iter_mut().find(|rule| rule.trigger == trigger) {
        toggle(
            if attack {
                &mut rule.atk_keys
            } else {
                &mut rule.def_keys
            },
            key,
        );
    }
    *config = config.normalized();
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_rows_cover_every_key_once() {
        let shown: Vec<_> = ROWS
            .iter()
            .flat_map(|(range, _)| &SPAMMER_KEY_LABELS[range.clone()])
            .collect();
        assert!(shown.iter().copied().eq(SPAMMER_KEY_LABELS));
    }

    #[test]
    fn dropping_a_key_drops_what_depended_on_it() {
        let mut config = SpammerConfig::default();
        toggle_key(&mut config, "Q");
        assert_eq!(config.keys, ["F1", "Q"]);
        set_shift(&mut config, true);
        assert_eq!(config.shift_mode.trigger_keys, ["F1"]);
        config.gear_switch.rules.push(GearSwitchRule {
            trigger: "F1".into(),
            atk_keys: vec![],
            def_keys: vec![],
        });
        toggle_gear(&mut config, "F1", true, "3");
        assert_eq!(config.gear_switch.rules[0].atk_keys, ["3"]);

        toggle_key(&mut config, "F1");
        assert_eq!(config.keys, ["Q"]);
        assert!(config.shift_mode.trigger_keys.is_empty());
        assert!(config.gear_switch.rules.is_empty());
    }
}
