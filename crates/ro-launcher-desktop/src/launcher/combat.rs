//! AutoPot, AutoBuff and Spammer: what they report, their switches, and how an edit reaches them.

use gpui_kit::*;
use ro_launcher_app::api::{self, CombatTool, ToolChanges};
use ro_launcher_app::models::autobuff::AutobuffStatusEvent;
use ro_launcher_app::models::autopot::AutopotStatusEvent;
use ro_launcher_app::models::game_client::{GameClientSnapshot, GameClientStatus};
use ro_launcher_app::models::server::ServerConfig;
use ro_launcher_app::models::spammer::SpammerStatusEvent;
use ro_tools_core::ClientProfile;

use super::Launcher;
use crate::saves::{Delivered, Unsaved};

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

    /// Keeps the latest reports. True if a tool that was on says it stopped.
    pub fn receive(
        &mut self,
        autopot: Option<AutopotStatusEvent>,
        autobuff: Option<AutobuffStatusEvent>,
        spammer: Option<SpammerStatusEvent>,
    ) -> bool {
        let stopped = [
            (CombatTool::Autopot, autopot.as_ref().map(|s| s.active)),
            (CombatTool::Autobuff, autobuff.as_ref().map(|s| s.active)),
            (CombatTool::Spammer, spammer.as_ref().map(|s| s.active)),
        ]
        .into_iter()
        .any(|(tool, active)| {
            let switch = self.switch(tool);
            active == Some(false) && switch.on && !switch.busy
        });
        // A last word from a tool that is already off says nothing about the current game.
        let listens = |tool| {
            let switch = self.switch(tool);
            switch.on || switch.busy
        };
        let autopot = autopot.filter(|_| listens(CombatTool::Autopot));
        let autobuff = autobuff.filter(|_| listens(CombatTool::Autobuff));
        let spammer = spammer.filter(|_| listens(CombatTool::Spammer));
        if let Some(status) = autopot {
            self.autopot = status;
        }
        if let Some(status) = autobuff {
            self.autobuff = status;
        }
        if let Some(status) = spammer {
            self.spammer = status;
        }
        stopped
    }

    /// Takes what the backend says is open and running. Another client starts from scratch, and a
    /// switch shows what its tool is really doing unless it is being changed right now.
    pub fn follow(&mut self, clients: &[GameClientSnapshot], running: &[CombatTool]) {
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
        let playing = self.client.is_some();
        for tool in [
            CombatTool::Autopot,
            CombatTool::Autobuff,
            CombatTool::Spammer,
        ] {
            let switch = self.switch_mut(tool);
            if switch.busy {
                continue;
            }
            switch.on = playing && running.contains(&tool);
            if !switch.on {
                self.forget_status(tool);
            }
        }
    }

    /// Keeps only why it stopped.
    fn forget_status(&mut self, tool: CombatTool) {
        match tool {
            CombatTool::Autopot => {
                self.autopot = AutopotStatusEvent {
                    error: self.autopot.error.take(),
                    ..Default::default()
                }
            }
            CombatTool::Autobuff => {
                self.autobuff = AutobuffStatusEvent {
                    error: self.autobuff.error.take(),
                    ..Default::default()
                }
            }
            CombatTool::Spammer => {
                self.spammer = SpammerStatusEvent {
                    error: self.spammer.error.take(),
                    ..Default::default()
                }
            }
        }
    }

    pub fn switch(&self, tool: CombatTool) -> &Switch {
        &self.switches[tool as usize]
    }

    /// AutoPot and AutoBuff pick their addresses when they start.
    pub fn reads_memory(&self) -> bool {
        [CombatTool::Autopot, CombatTool::Autobuff]
            .into_iter()
            .any(|tool| self.switch(tool).on || self.switch(tool).busy)
    }

    fn switch_mut(&mut self, tool: CombatTool) -> &mut Switch {
        &mut self.switches[tool as usize]
    }

    pub fn keep_failures(&mut self, delivered: Delivered) {
        if self.client.as_ref().map(|client| &client.client_id) != Some(&delivered.client) {
            return;
        }
        for (tool, error) in delivered.failures {
            let switch = self.switch_mut(tool);
            // Switched off meanwhile: there was nothing left to update.
            if switch.on {
                switch.error = Some(error);
            }
        }
    }

    /// Only the tools whose settings changed, and only if they are acting on that same server.
    fn running_changes(&self, before: &ServerConfig, after: &ServerConfig) -> Option<ToolChanges> {
        let client = self
            .client
            .as_ref()
            .filter(|client| client.server_id == after.id)?;
        let on = |tool| self.switch(tool).on;
        let changes = ToolChanges {
            client_id: client.client_id.clone(),
            autopot: (on(CombatTool::Autopot) && before.autopot != after.autopot)
                .then(|| after.autopot.clone()),
            autobuff: (on(CombatTool::Autobuff) && before.autobuff != after.autobuff)
                .then(|| after.autobuff.clone()),
            spammer: (on(CombatTool::Spammer) && before.spammer != after.spammer)
                .then(|| after.spammer.clone()),
        };
        let any =
            changes.autopot.is_some() || changes.autobuff.is_some() || changes.spammer.is_some();
        any.then_some(changes)
    }
}

impl Launcher {
    /// The client the tools can act on, when it belongs to the selected server.
    pub fn playing(&self) -> Option<&GameClientSnapshot> {
        let selected = self.selected.as_ref()?;
        let client = self.combat.client.as_ref()?;
        (&client.server_id == selected).then_some(client)
    }

    /// Whether the system lets this tool work. All press keys; the Spammer also has to see them.
    pub fn permitted(&self, tool: CombatTool) -> bool {
        self.input.can_press && (tool != CombatTool::Spammer || self.input.can_see_keyboard)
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
        let unsaved = Unsaved {
            tools: changes,
            ..Unsaved::put(self.servers[index].clone())
        };
        self.write(unsaved, cx);
    }

    pub fn switch_tool(&mut self, tool: CombatTool, on: bool, cx: &mut Context<Self>) {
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
        let asked = client.clone();
        let request = self.backend.run(move |app, host| async move {
            if on {
                api::start_tool(host, &app, &asked, tool, server).await
            } else {
                api::stop_tool(&app, &asked, tool).await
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
                    // What could not be stopped is still on.
                    switch.on = !on;
                    switch.error = Some(error);
                }
                this.refresh_clients(cx);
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
        combat.follow(
            &[client("a", server, GameClientStatus::Running)],
            &[CombatTool::Autopot],
        );
        combat
    }

    #[test]
    fn a_switch_shows_what_its_tool_is_doing() {
        let mut combat = playing("s");
        let clients = [client("a", "s", GameClientStatus::Running)];
        assert!(combat.switch(CombatTool::Autopot).on);
        assert!(!combat.switch(CombatTool::Spammer).on);

        // Being switched on: the backend may not know about it yet.
        combat.switch_mut(CombatTool::Spammer).on = true;
        combat.switch_mut(CombatTool::Spammer).busy = true;
        combat.follow(&clients, &[]);
        assert!(!combat.switch(CombatTool::Autopot).on);
        assert!(combat.switch(CombatTool::Spammer).on);
    }

    #[test]
    fn another_client_starts_from_scratch() {
        let mut combat = playing("s");
        combat.switch_mut(CombatTool::Autopot).busy = true;
        combat.follow(&[client("b", "s", GameClientStatus::Running)], &[]);
        assert_eq!(*combat.switch(CombatTool::Autopot), Switch::default());
    }

    #[test]
    fn only_a_tool_that_was_on_can_report_that_it_stopped() {
        let mut combat = playing("s");
        let stopped = || Some(SpammerStatusEvent::default());
        assert!(!combat.receive(None, None, stopped()));
        assert!(combat.receive(Some(AutopotStatusEvent::default()), None, None));
    }

    #[test]
    fn tools_need_exactly_one_running_client() {
        let mut combat = playing("s");
        let two = [
            client("a", "s", GameClientStatus::Running),
            client("b", "s", GameClientStatus::Running),
        ];
        combat.follow(&two, &[CombatTool::Autopot]);
        assert!(combat.client.is_none());
        combat.follow(&[client("a", "s", GameClientStatus::Launching)], &[]);
        assert!(combat.client.is_none());
    }

    #[test]
    fn an_edit_only_reaches_the_tool_it_changes_on_the_server_being_played() {
        let before = ServerConfig::new("S", "/game/Ragexe.exe");
        let mut after = before.clone();
        after.autopot.hp_percent = 42;
        after.spammer.delay_ms = 42;

        let changes = playing(&before.id)
            .running_changes(&before, &after)
            .unwrap();
        assert_eq!(changes.client_id, "a");
        assert_eq!(changes.autopot.unwrap().hp_percent, 42);
        assert!(changes.spammer.is_none(), "the spammer is off");

        let elsewhere = playing("other").running_changes(&before, &after);
        assert!(elsewhere.is_none());
    }
}
