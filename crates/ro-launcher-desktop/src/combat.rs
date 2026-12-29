//! AutoPot, AutoBuff and Spammer: what they report, their switches, and how an edit reaches them.

use gpui_kit::*;
use ro_launcher_app::api;
use ro_launcher_app::models::autobuff::AutobuffStatusEvent;
use ro_launcher_app::models::autopot::AutopotStatusEvent;
use ro_launcher_app::models::game_client::{GameClientSnapshot, GameClientStatus};
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::spammer::SpammerStatusEvent;
use ro_tools_core::ClientProfile;

use crate::backend::Tool;
use crate::launcher::Launcher;
use crate::saves::Unsaved;

/// What the player asked for. What the tool is really doing is in its status.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Switch {
    pub on: bool,
    /// Starting or stopping.
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Combat {
    pub autopot: AutopotStatusEvent,
    pub autobuff: AutobuffStatusEvent,
    pub spammer: SpammerStatusEvent,
    pub profiles: Vec<ClientProfile>,
    switches: [Switch; 3],
    /// The one running client the tools can act on.
    client: Option<GameClientSnapshot>,
}

impl Combat {
    pub fn new() -> Self {
        Self {
            profiles: api::list_client_profiles(),
            ..Self::default()
        }
    }

    pub fn receive(
        &mut self,
        autopot: Option<AutopotStatusEvent>,
        autobuff: Option<AutobuffStatusEvent>,
        spammer: Option<SpammerStatusEvent>,
    ) {
        if let Some(status) = autopot {
            self.autopot = status;
        }
        if let Some(status) = autobuff {
            self.autobuff = status;
        }
        if let Some(status) = spammer {
            self.spammer = status;
        }
    }

    /// The backend stops the tools when their client closes; a new client starts with all off.
    pub fn follow(&mut self, clients: &[GameClientSnapshot]) {
        let client = match clients {
            [client] if client.status == GameClientStatus::Running => Some(client.clone()),
            _ => None,
        };
        let id = |client: &Option<GameClientSnapshot>| {
            client.as_ref().map(|client| client.client_id.clone())
        };
        if id(&client) != id(&self.client) {
            self.switches = Default::default();
            self.autopot = Default::default();
            self.autobuff = Default::default();
            self.spammer = Default::default();
        }
        self.client = client;
    }

    pub fn switch(&self, tool: Tool) -> &Switch {
        &self.switches[tool as usize]
    }

    fn switch_mut(&mut self, tool: Tool) -> &mut Switch {
        &mut self.switches[tool as usize]
    }

    fn runs(&self, server_id: &str) -> bool {
        self.client
            .as_ref()
            .is_some_and(|client| client.server_id == server_id)
    }

    /// Only the tools whose settings changed, and only if they are acting on that same server.
    fn running_changes(&self, before: &ServerConfig, after: &ServerConfig) -> Unsaved {
        let on = |tool| self.runs(&after.id) && self.switch(tool).on;
        Unsaved {
            servers: Vec::new(),
            autopot: (on(Tool::Autopot) && before.autopot != after.autopot)
                .then(|| after.autopot.clone()),
            autobuff: (on(Tool::Autobuff) && before.autobuff != after.autobuff)
                .then(|| after.autobuff.clone()),
            spammer: (on(Tool::Spammer) && before.spammer != after.spammer)
                .then(|| after.spammer.clone()),
        }
    }
}

impl Launcher {
    /// The client the tools can act on, when it belongs to the selected server.
    pub fn playing(&self) -> Option<&GameClientSnapshot> {
        let selected = self.selected.as_ref()?;
        let client = self.combat.client.as_ref()?;
        (&client.server_id == selected).then_some(client)
    }

    /// Changes a server's settings. It shows at once, and running tools get it after the disk does.
    pub fn edit_server(
        &mut self,
        id: &str,
        edit: impl FnOnce(&mut ServerConfig),
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.servers.iter().position(|server| server.id == id) else {
            return;
        };
        let mut edited = self.servers[index].clone();
        edit(&mut edited);
        cx.notify();
        if let Err(error) = edited.validate() {
            self.error = Some(error);
            return;
        }
        self.error = None;
        let changes = self.combat.running_changes(&self.servers[index], &edited);
        self.servers[index] = edited;
        let request = self.backend.save(Unsaved {
            servers: self.servers.clone(),
            ..changes
        });
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(failures) => {
                        for (tool, error) in failures {
                            let switch = this.combat.switch_mut(tool);
                            // Switched off meanwhile: there was nothing left to update.
                            if switch.on {
                                switch.error = Some(error);
                            }
                        }
                    }
                    Err(error) => this.error = Some(format!("No se pudo guardar: {error}")),
                }
                cx.notify();
            })
        })
        .detach();
    }

    pub fn switch_tool(&mut self, tool: Tool, on: bool, cx: &mut Context<Self>) {
        let Some(client) = self.playing().map(|client| client.client_id.clone()) else {
            return;
        };
        let (Some(server), Some(settings)) = (self.selected_server(), &self.settings) else {
            return;
        };
        let mut server = server.clone();
        server
            .runner
            .get_or_insert_with(|| settings.default_runner.clone());
        let switch = self.combat.switch_mut(tool);
        if switch.busy || switch.on == on {
            return;
        }
        *switch = Switch {
            on,
            busy: true,
            error: None,
        };
        let request = self.backend.run(move |app, host| async move {
            match (tool, on) {
                (Tool::Autopot, true) => api::start_autopot(host, &app, server).await,
                (Tool::Autopot, false) => api::stop_autopot(&app).await,
                (Tool::Autobuff, true) => api::start_autobuff(host, &app, server).await,
                (Tool::Autobuff, false) => api::stop_autobuff(&app).await,
                (Tool::Spammer, true) => api::start_spammer(host, &app, server).await,
                (Tool::Spammer, false) => api::stop_spammer(&app).await,
            }
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = request.await;
            this.update(cx, |this, cx| {
                // The game may have closed meanwhile, and another one may be open by now.
                let current = this.combat.client.as_ref().map(|client| &client.client_id);
                if current != Some(&client) {
                    return;
                }
                let switch = this.combat.switch_mut(tool);
                switch.busy = false;
                if let Err(error) = result {
                    switch.on = false;
                    switch.error = Some(error);
                }
                cx.notify();
            })
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*` brings its own `test`.
    use core::prelude::v1::test;

    use super::*;

    fn client(id: &str, server: &str, status: GameClientStatus) -> GameClientSnapshot {
        GameClientSnapshot {
            client_id: id.into(),
            server_id: server.into(),
            server_name: server.into(),
            status,
            pid: Some(1),
            memory_access: None,
            profile_memory: None,
        }
    }

    fn playing(server: &str) -> Combat {
        let mut combat = Combat::default();
        combat.follow(&[client("a", server, GameClientStatus::Running)]);
        combat.switch_mut(Tool::Autopot).on = true;
        combat
    }

    #[test]
    fn switches_survive_an_update_but_not_another_client() {
        let mut combat = playing("s");
        combat.follow(&[client("a", "s", GameClientStatus::Running)]);
        assert!(combat.switch(Tool::Autopot).on);
        combat.follow(&[client("b", "s", GameClientStatus::Running)]);
        assert!(!combat.switch(Tool::Autopot).on);
    }

    #[test]
    fn tools_need_exactly_one_running_client() {
        let mut combat = playing("s");
        combat.follow(&[
            client("a", "s", GameClientStatus::Running),
            client("b", "s", GameClientStatus::Running),
        ]);
        assert!(!combat.runs("s"));
        combat.follow(&[client("a", "s", GameClientStatus::Launching)]);
        assert!(!combat.runs("s"));
    }

    #[test]
    fn an_edit_only_reaches_the_tool_it_changes_on_the_server_being_played() {
        let before = ServerConfig::new("S", "/game/Ragexe.exe");
        let mut after = before.clone();
        after.autopot.hp_percent = 42;
        after.spammer.delay_ms = 42;

        let changes = playing(&before.id).running_changes(&before, &after);
        assert_eq!(changes.autopot.unwrap().hp_percent, 42);
        assert!(changes.spammer.is_none(), "the spammer is off");

        let elsewhere = playing("other").running_changes(&before, &after);
        assert!(elsewhere.autopot.is_none());
    }
}
