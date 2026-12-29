//! Edits waiting to be written. The window posts as fast as the player moves a slider; the writer
//! takes everything at once, so the disk always ends with the latest edit.

use std::sync::{Mutex, MutexGuard, PoisonError};

use ro_launcher_app::api::ToolChanges;
use ro_launcher_app::models::server::ServerConfig;

/// The whole server list, and what the running tools have to hear about it.
#[derive(Default)]
pub struct Unsaved {
    pub servers: Vec<ServerConfig>,
    pub changes: Option<ToolChanges>,
}

impl Unsaved {
    pub fn servers(servers: Vec<ServerConfig>) -> Self {
        Self {
            servers,
            changes: None,
        }
    }

    /// This edit on top of an earlier one that was not written yet.
    fn over(self, earlier: Self) -> Self {
        let changes = match (self.changes, earlier.changes) {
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
        Self {
            servers: self.servers,
            changes,
        }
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

    /// Waits its turn and writes everything that is left. `None` means an earlier turn already
    /// wrote it. After a failure the edits stay here, so whoever comes next tries again.
    pub async fn write(
        &self,
        save: impl FnOnce(Vec<ServerConfig>) -> Result<(), String>,
    ) -> Result<Option<ToolChanges>, String> {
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
        Ok(unsaved.changes)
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

    fn unsaved(name: &str, changes: Option<ToolChanges>) -> Unsaved {
        Unsaved {
            servers: vec![ServerConfig::new(name, "/game/Ragexe.exe")],
            changes,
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

    fn write(saves: &Saves, disk: &RefCell<Vec<String>>) -> Result<Option<ToolChanges>, String> {
        saves
            .write(|servers| {
                disk.borrow_mut().push(servers[0].name.clone());
                Ok(())
            })
            .now_or_never()
            .unwrap()
    }

    #[test]
    fn a_burst_is_written_once_with_the_last_edit_of_each_tool() {
        let (saves, disk) = (Saves::default(), RefCell::default());
        saves.post(unsaved("first", autopot("a", 10)));
        saves.post(unsaved("second", autopot("a", 20)));
        let spammer = ToolChanges {
            client_id: "a".into(),
            spammer: Some(SpammerConfig::default()),
            ..Default::default()
        };
        saves.post(unsaved("third", Some(spammer)));

        let changes = write(&saves, &disk).unwrap().unwrap();
        assert_eq!(changes.autopot.unwrap().hp_percent, 20);
        assert!(changes.spammer.is_some());
        assert!(write(&saves, &disk).unwrap().is_none());
        assert_eq!(*disk.borrow(), ["third"]);
    }

    #[test]
    fn an_edit_for_an_earlier_game_is_saved_but_not_sent_to_the_next_one() {
        let (saves, disk) = (Saves::default(), RefCell::default());
        saves.post(unsaved("first", autopot("a", 10)));
        let spammer = ToolChanges {
            client_id: "b".into(),
            spammer: Some(SpammerConfig::default()),
            ..Default::default()
        };
        saves.post(unsaved("second", Some(spammer)));
        let changes = write(&saves, &disk).unwrap().unwrap();
        assert_eq!(changes.client_id, "b");
        assert!(changes.autopot.is_none());
    }

    #[test]
    fn a_failed_save_is_tried_again_by_the_next_one() {
        let (saves, disk) = (Saves::default(), RefCell::default());
        let fail = |saves: &Saves| {
            let result = saves.write(|_| Err("disk full".into())).now_or_never();
            assert!(result.unwrap().is_err());
        };
        saves.post(unsaved("first", autopot("a", 10)));
        fail(&saves);
        fail(&saves);
        assert!(write(&saves, &disk).unwrap().is_some());
        assert_eq!(*disk.borrow(), ["first"]);
    }

    #[test]
    fn an_edit_made_while_a_save_fails_wins_over_the_failed_one() {
        let (saves, disk) = (Saves::default(), RefCell::default());
        saves.post(unsaved("first", autopot("a", 10)));
        let result = saves.write(|_| {
            saves.post(unsaved("second", None));
            Err("disk full".into())
        });
        assert!(result.now_or_never().unwrap().is_err());
        assert!(write(&saves, &disk).unwrap().is_some());
        assert_eq!(*disk.borrow(), ["second"]);
    }
}
