//! Edits waiting to be written. The window posts as fast as the player moves a slider; the writer
//! takes everything at once, so the disk always ends with the latest edit.

use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};

use ro_launcher_app::api::{CombatTool, ServerChanges, ToolChanges};
use ro_launcher_app::models::server::ServerConfig;

/// What changed in the server list, and what the running tools have to hear about it.
#[derive(Default)]
pub struct Unsaved {
    pub servers: ServerChanges,
    pub tools: Option<ToolChanges>,
}

/// The client the tools were working on, and those that kept their previous settings.
#[derive(Default)]
pub struct Delivered {
    pub client: String,
    pub failures: Vec<(CombatTool, String)>,
}

impl Unsaved {
    pub fn put(server: ServerConfig) -> Self {
        Self {
            servers: ServerChanges {
                put: vec![server],
                removed: Vec::new(),
            },
            tools: None,
        }
    }

    pub fn removed(id: String) -> Self {
        Self {
            servers: ServerChanges {
                put: Vec::new(),
                removed: vec![id],
            },
            tools: None,
        }
    }

    /// This edit on top of an earlier one that was not written yet.
    fn over(self, earlier: Self) -> Self {
        let mut servers = earlier.servers;
        let newer = |id: &String| self.servers.put.iter().any(|server| &server.id == id);
        servers
            .put
            .retain(|server| !newer(&server.id) && !self.servers.removed.contains(&server.id));
        servers.removed.retain(|id| !newer(id));
        servers.put.extend(self.servers.put);
        servers.removed.extend(self.servers.removed);
        let tools = match (self.tools, earlier.tools) {
            (Some(new), Some(old)) if new.client_id == old.client_id => Some(ToolChanges {
                client_id: new.client_id,
                autopot: new.autopot.or(old.autopot),
                autobuff: new.autobuff.or(old.autobuff),
                spammer: new.spammer.or(old.spammer),
            }),
            // Another game is open by now: what was meant for the first one is only saved.
            (Some(new), _) => Some(new),
            (None, old) => old,
        };
        Self { servers, tools }
    }
}

#[derive(Default)]
pub struct Saves {
    waiting: Mutex<Option<Unsaved>>,
    writer: tokio::sync::Mutex<()>,
}

impl Saves {
    pub fn post(&self, unsaved: Unsaved) {
        let mut waiting = self.waiting();
        let merged = match waiting.take() {
            Some(earlier) => unsaved.over(earlier),
            None => unsaved,
        };
        *waiting = Some(merged);
    }

    /// Waits its turn, writes everything that is left and then hands the tools their part. The turn
    /// covers both, so the tools hear about edits in the order they were made. `None` means an
    /// earlier turn already did it. After a failure the edits stay here for whoever comes next.
    pub async fn write<F: Future<Output = Vec<(CombatTool, String)>>>(
        &self,
        save: impl FnOnce(ServerChanges) -> Result<(), String>,
        deliver: impl FnOnce(ToolChanges) -> F,
    ) -> Result<Option<Delivered>, String> {
        let _turn = self.writer.lock().await;
        let Some(unsaved) = self.waiting().take() else {
            return Ok(None);
        };
        if let Err(error) = save(unsaved.servers.clone()) {
            let mut waiting = self.waiting();
            *waiting = Some(match waiting.take() {
                Some(newer) => newer.over(unsaved),
                None => unsaved,
            });
            return Err(error);
        }
        let Some(tools) = unsaved.tools else {
            return Ok(None);
        };
        Ok(Some(Delivered {
            client: tools.client_id.clone(),
            failures: deliver(tools).await,
        }))
    }

    pub fn pending(&self) -> bool {
        self.waiting().is_some()
    }

    fn waiting(&self) -> MutexGuard<'_, Option<Unsaved>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use futures::FutureExt;
    use ro_tools_core::{AutopotConfig, SpammerConfig};

    use super::*;

    fn server(id: &str, name: &str) -> ServerConfig {
        let mut server = ServerConfig::new(name, "/game/Ragexe.exe");
        server.id = id.into();
        server
    }

    fn unsaved(name: &str, tools: Option<ToolChanges>) -> Unsaved {
        Unsaved {
            tools,
            ..Unsaved::put(server("s", name))
        }
    }

    fn autopot(client: &str, hp_percent: u32) -> Option<ToolChanges> {
        Some(ToolChanges {
            client_id: client.into(),
            autopot: Some(AutopotConfig {
                hp_percent,
                ..Default::default()
            }),
            ..Default::default()
        })
    }

    fn spammer(client: &str) -> Option<ToolChanges> {
        Some(ToolChanges {
            client_id: client.into(),
            spammer: Some(SpammerConfig::default()),
            ..Default::default()
        })
    }

    #[derive(Default)]
    struct World {
        saves: Saves,
        disk: RefCell<Vec<ServerChanges>>,
        tools: RefCell<Vec<ToolChanges>>,
    }

    impl World {
        async fn write(&self) {
            self.saves
                .write(
                    |servers| {
                        self.disk.borrow_mut().push(servers);
                        Ok(())
                    },
                    async |tools| {
                        self.tools.borrow_mut().push(tools);
                        Vec::new()
                    },
                )
                .await
                .unwrap();
        }

        fn fail(&self) {
            let result = self
                .saves
                .write(|_| Err("disk full".into()), async |_| unreachable!())
                .now_or_never();
            assert!(result.unwrap().is_err());
        }

        fn names(&self) -> Vec<String> {
            let disk = self.disk.borrow();
            let put = disk.iter().flat_map(|servers| &servers.put);
            put.map(|server| server.name.clone()).collect()
        }
    }

    #[test]
    fn a_burst_is_written_once_with_the_last_edit_of_each_tool() {
        let world = World::default();
        world.saves.post(unsaved("first", autopot("a", 10)));
        world.saves.post(unsaved("second", autopot("a", 20)));
        world.saves.post(unsaved("third", spammer("a")));
        world.write().now_or_never().unwrap();
        world.write().now_or_never().unwrap();

        assert_eq!(world.names(), ["third"]);
        let tools = world.tools.borrow();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].autopot.as_ref().unwrap().hp_percent, 20);
        assert!(tools[0].spammer.is_some());
    }

    #[test]
    fn edits_to_different_servers_do_not_replace_each_other() {
        let world = World::default();
        world.saves.post(Unsaved::put(server("a", "A")));
        world.saves.post(Unsaved::put(server("b", "B")));
        world.saves.post(Unsaved::removed("a".into()));
        world.write().now_or_never().unwrap();
        assert_eq!(world.names(), ["B"]);
        assert_eq!(world.disk.borrow()[0].removed, ["a"]);
    }

    #[test]
    fn an_edit_for_an_earlier_game_is_saved_but_not_sent_to_the_next_one() {
        let world = World::default();
        world.saves.post(unsaved("first", autopot("a", 10)));
        world.saves.post(unsaved("second", spammer("b")));
        world.write().now_or_never().unwrap();
        let tools = world.tools.borrow();
        assert_eq!(tools[0].client_id, "b");
        assert!(tools[0].autopot.is_none());
    }

    #[test]
    fn a_failed_save_is_tried_again_under_newer_edits() {
        let world = World::default();
        world.saves.post(unsaved("first", autopot("a", 10)));
        world.fail();
        world.fail();
        world.saves.post(unsaved("second", None));
        world.write().now_or_never().unwrap();
        assert_eq!(world.names(), ["second"]);
        assert!(world.tools.borrow()[0].autopot.is_some());
    }

    #[test]
    fn a_later_edit_waits_until_the_tools_have_the_earlier_one() {
        let world = World::default();
        let (release, wait) = futures::channel::oneshot::channel::<()>();
        world.saves.post(unsaved("first", autopot("a", 10)));
        let mut first = Box::pin(world.saves.write(
            |_| Ok(()),
            async |_| {
                wait.await.unwrap();
                Vec::new()
            },
        ));
        assert!((&mut first).now_or_never().is_none());

        world.saves.post(unsaved("second", autopot("a", 20)));
        let mut second = Box::pin(world.write());
        assert!((&mut second).now_or_never().is_none());
        release.send(()).unwrap();
        assert!(first.now_or_never().is_some());
        assert!(second.now_or_never().is_some());
        assert_eq!(world.tools.borrow().len(), 1);
    }
}
