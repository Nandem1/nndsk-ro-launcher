use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Disableable, IconName, Sizable, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use ro_launcher_app::api::CombatTool;
use ro_launcher_app::models::server::ServerConfig;
use ro_tools_core::AutobuffRule;
use ro_tools_core::spammer::keys::SPAMMER_KEY_LABELS;

use super::{CombatView, commit_to, memory_problem, note};
use crate::launcher::Launcher;
use crate::theme::*;
use crate::ui::controls::{Draft, key_options, picker};
use crate::ui::motion::unfold;
use crate::ui::{caption, card};

struct Preset(&'static str, u32, &'static str);

const PRESETS: [(&str, &[Preset]); 3] = [
    (
        "Pociones",
        &[
            Preset("Concentration Potion", 37, "F1"),
            Preset("Awakening Potion", 38, "F2"),
            Preset("Berserk Potion", 39, "F3"),
        ],
    ),
    (
        "Resistencia",
        &[
            Preset("Fireproof Potion", 910, "F4"),
            Preset("Waterproof Potion", 908, "F5"),
            Preset("Windproof Potion", 911, "F6"),
            Preset("Earthproof Potion", 909, "F7"),
        ],
    ),
    (
        "Cajas",
        &[
            Preset("Box of Gloom", 3, "F8"),
            Preset("Sunlight Box", 184, "F9"),
        ],
    ),
];

const KEY: f32 = 76.;
const NUMBER: f32 = 72.;

/// The editable text of one rule.
pub(super) struct RuleDrafts {
    id: String,
    label: Entity<Draft>,
    status: Entity<Draft>,
    cooldown: Entity<Draft>,
    priority: Entity<Draft>,
}

impl RuleDrafts {
    pub(super) fn all(&self) -> [&Entity<Draft>; 4] {
        [&self.label, &self.status, &self.cooldown, &self.priority]
    }

    fn new(
        launcher: &Entity<Launcher>,
        server: &str,
        rule: &AutobuffRule,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let commit = commit_to(launcher, server);
        let number = |set: fn(&mut AutobuffRule, u32)| {
            let (commit, id) = (commit.clone(), rule.id.clone());
            move |text: String, cx: &mut App| {
                if let Ok(value) = text.trim().parse() {
                    let id = id.clone();
                    commit(
                        cx,
                        Box::new(move |server| edit_rule(server, &id, |rule| set(rule, value))),
                    );
                }
            }
        };
        let rename = {
            let (commit, id) = (commit.clone(), rule.id.clone());
            move |text: String, cx: &mut App| {
                let (id, label) = (id.clone(), text.trim().to_string());
                commit(
                    cx,
                    Box::new(move |server| edit_rule(server, &id, |rule| rule.label = label)),
                );
            }
        };
        Self {
            id: rule.id.clone(),
            label: Draft::new(rule.label.clone(), rename, window, cx),
            status: Draft::new(
                rule.status_id.to_string(),
                number(|rule, value| rule.status_id = value),
                window,
                cx,
            ),
            cooldown: Draft::new(
                rule.cooldown_ms.to_string(),
                number(|rule, value| rule.cooldown_ms = u64::from(value).clamp(100, 60_000)),
                window,
                cx,
            ),
            priority: Draft::new(
                rule.priority.to_string(),
                number(|rule, value| rule.priority = value),
                window,
                cx,
            ),
        }
    }

    fn show(&self, rule: &AutobuffRule, window: &mut Window, cx: &mut App) {
        let texts = [
            rule.label.clone(),
            rule.status_id.to_string(),
            rule.cooldown_ms.to_string(),
            rule.priority.to_string(),
        ];
        for (draft, text) in self.all().into_iter().zip(texts) {
            draft.update(cx, |draft, cx| draft.show(text, window, cx));
        }
    }
}

/// One set of fields per rule, in the order of the rules.
pub(super) fn sync_rules(
    launcher: &Entity<Launcher>,
    server: &ServerConfig,
    drafts: &mut Vec<RuleDrafts>,
    window: &mut Window,
    cx: &mut App,
) {
    let mut old = std::mem::take(drafts);
    for rule in &server.autobuff.rules {
        let kept = old.iter().position(|draft| draft.id == rule.id);
        let draft = match kept {
            Some(index) => old.swap_remove(index),
            None => RuleDrafts::new(launcher, &server.id, rule, window, cx),
        };
        draft.show(rule, window, cx);
        drafts.push(draft);
    }
}

fn edit_rule(server: &mut ServerConfig, id: &str, edit: impl FnOnce(&mut AutobuffRule)) {
    let rules = &mut server.autobuff.rules;
    if let Some(rule) = rules.iter_mut().find(|rule| rule.id == id) {
        edit(rule);
    }
}

fn add_preset(server: &mut ServerConfig, label: &str, status_id: u32, key: &str) {
    let rules = &mut server.autobuff.rules;
    let priority = rules.iter().map(|rule| rule.priority).max().unwrap_or(0);
    rules.push(AutobuffRule {
        id: uuid::Uuid::new_v4().to_string(),
        label: label.into(),
        status_id,
        key: key.into(),
        cooldown_ms: 1_000,
        priority: priority.saturating_add(10),
        enabled: true,
    });
}

/// Starts off, with a status number nobody uses yet, until the player fills it in.
fn add_custom(server: &mut ServerConfig) {
    let used = |id| {
        server
            .autobuff
            .rules
            .iter()
            .any(|rule| rule.status_id == id)
    };
    let status_id = (1..).find(|&id| !used(id)).unwrap_or(u32::MAX);
    add_preset(server, "Nuevo buff", status_id, "F1");
    if let Some(rule) = server.autobuff.rules.last_mut() {
        rule.enabled = false;
    }
}

impl CombatView {
    pub(super) fn render_autobuff(
        &self,
        server: &ServerConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let rules = &server.autobuff.rules;
        let launcher = self.launcher.read(cx);
        let status = launcher.combat.autobuff.clone();
        let busy = launcher.combat.switch(CombatTool::Autobuff).busy;
        let playing = launcher.playing().is_some();
        let access = status
            .memory_access
            .or_else(|| launcher.playing().and_then(|client| client.memory_access));
        let readable = access.is_some_and(|access| access.usable());
        let any_enabled = rules.iter().any(|rule| rule.enabled);
        let state = match (
            self.unavailable(CombatTool::Autobuff, cx),
            &status.last_applied_rule,
        ) {
            (Some(reason), _) => reason.to_string(),
            _ if !any_enabled => "Activa al menos un buff".into(),
            (None, Some(buff)) => {
                format!(
                    "Último: {buff} · {} estados detectados",
                    status.active_statuses
                )
            }
            (None, None) => format!("{} estados detectados", status.active_statuses),
        };
        let presets_open = self.presets_open || rules.is_empty();
        let catalogue = unfold("presets-list", presets_open, window, cx, |_| {
            div().pt_3().child(self.render_presets(server, busy))
        });
        card()
            .child(self.header(
                CombatTool::Autobuff,
                state,
                status.active && status.last_applied_rule.is_some(),
                playing && readable && any_enabled,
                cx,
            ))
            .child(
                v_flex()
                    .child(
                        h_flex().child(
                            Button::new("presets")
                                .small()
                                // Without buffs there is nothing else to show.
                                .disabled(rules.is_empty())
                                .icon(if presets_open {
                                    IconName::ChevronUp
                                } else {
                                    IconName::Plus
                                })
                                .label(if presets_open {
                                    "Ocultar catálogo"
                                } else {
                                    "Agregar buff"
                                })
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.presets_open = !this.presets_open;
                                    cx.notify();
                                })),
                        ),
                    )
                    .children(catalogue),
            )
            .when(!rules.is_empty(), |panel| {
                let drafts = self.fields.iter().flat_map(|fields| &fields.rules);
                panel.child(rule_titles()).children(
                    rules
                        .iter()
                        .zip(drafts)
                        .map(|(rule, drafts)| self.render_rule(server, rule, drafts, busy, cx)),
                )
            })
            .child(caption(
                "Activa cada buff y elige la tecla donde lo tienes en el juego.",
            ))
            .map(|panel| {
                if let Some(error) = self.tool_error(CombatTool::Autobuff, cx) {
                    panel.child(note(BAD, error))
                } else if let Some(problem) = memory_problem(access).filter(|_| playing) {
                    panel.child(note(WARN, problem))
                } else {
                    panel
                }
            })
    }

    fn render_presets(&self, server: &ServerConfig, busy: bool) -> Div {
        let rules = &server.autobuff.rules;
        let custom = self.commit(&server.id);
        v_flex()
            .gap_2()
            .children(PRESETS.map(|(group, presets)| {
                h_flex()
                    .gap_1()
                    .flex_wrap()
                    .child(caption(group).w(px(72.)))
                    .children(presets.iter().map(|&Preset(label, status_id, key)| {
                        let commit = self.commit(&server.id);
                        let taken = rules.iter().any(|rule| rule.status_id == status_id);
                        Button::new(label)
                            .small()
                            .label(label)
                            .disabled(busy || taken)
                            .on_click(move |_, _, cx| {
                                commit(
                                    cx,
                                    Box::new(move |server| {
                                        add_preset(server, label, status_id, key)
                                    }),
                                );
                            })
                    }))
            }))
            .child(
                h_flex().gap_1().child(caption("Otro").w(px(72.))).child(
                    Button::new("custom-buff")
                        .small()
                        .icon(IconName::Plus)
                        .label("Manual")
                        .disabled(busy)
                        .on_click(move |_, _, cx| custom(cx, Box::new(add_custom))),
                ),
            )
    }

    fn render_rule(
        &self,
        server: &ServerConfig,
        rule: &AutobuffRule,
        drafts: &RuleDrafts,
        busy: bool,
        cx: &App,
    ) -> Div {
        let (enable, choose, remove) = {
            let commit = self.commit(&server.id);
            (commit.clone(), commit.clone(), commit)
        };
        let id = |part: &str| SharedString::from(format!("{part}-{}", rule.id));
        let (enabled_id, key_id, removed_id) = (rule.id.clone(), rule.id.clone(), rule.id.clone());
        let number = |draft, name: &str| {
            div().w(px(NUMBER)).child(Draft::field(
                draft,
                format!("{name} de {}", rule.label),
                busy,
                cx,
            ))
        };
        h_flex()
            .gap_2()
            .child(
                Checkbox::new(id("buff"))
                    .accessibility_label(rule.label.clone())
                    .checked(rule.enabled)
                    .disabled(busy)
                    .on_change(move |on, _, cx| {
                        let (id, on) = (enabled_id.clone(), *on);
                        enable(
                            cx,
                            Box::new(move |server| {
                                edit_rule(server, &id, |rule| rule.enabled = on)
                            }),
                        );
                    }),
            )
            .child(div().flex_1().min_w_0().child(Draft::field(
                &drafts.label,
                "Nombre del buff",
                busy,
                cx,
            )))
            .child(number(&drafts.status, "Número de estado"))
            .child(div().w(px(KEY)).child(picker(
                id("buff-key"),
                rule.key.clone(),
                key_options(SPAMMER_KEY_LABELS.iter().copied()),
                busy,
                move |key, cx| {
                    let (id, key) = (key_id.clone(), key.to_string());
                    choose(
                        cx,
                        Box::new(move |server| edit_rule(server, &id, |rule| rule.key = key)),
                    );
                },
            )))
            .child(number(&drafts.cooldown, "Espera"))
            .child(number(&drafts.priority, "Prioridad"))
            .child(
                Button::new(id("buff-remove"))
                    .xsmall()
                    .ghost()
                    .icon(IconName::Close)
                    .tooltip("Quitar")
                    .disabled(busy)
                    .on_click(move |_, _, cx| {
                        let id = removed_id.clone();
                        remove(
                            cx,
                            Box::new(move |server| {
                                server.autobuff.rules.retain(|rule| rule.id != id);
                            }),
                        );
                    }),
            )
    }
}

fn rule_titles() -> Div {
    h_flex()
        .gap_2()
        .child(div().w(px(16.)))
        .child(caption("Buff").flex_1())
        .child(caption("Estado n.º").w(px(NUMBER)))
        .child(caption("Tecla").w(px(KEY)))
        .child(caption("Espera ms").w(px(NUMBER)))
        .child(caption("Prioridad").w(px(NUMBER)))
        .child(div().w(px(20.)))
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn every_way_of_adding_a_buff_leaves_a_valid_server() {
        let mut server = ServerConfig::new("S", "/game/Ragexe.exe");
        add_custom(&mut server);
        for Preset(label, status_id, key) in PRESETS.iter().flat_map(|(_, presets)| *presets) {
            add_preset(&mut server, label, *status_id, key);
        }
        for _ in 0..4 {
            add_custom(&mut server);
        }
        server.validate().unwrap();
        assert!(!server.autobuff.rules[0].enabled);
    }
}
