//! Edits waiting to be written. The window posts as fast as the player moves a slider; the writer
//! takes everything at once, so the disk always ends with the latest edit.

use std::sync::{Mutex, PoisonError};

use ro_launcher_app::models::server::ServerConfig;
use ro_tools_core::{AutobuffConfig, AutopotConfig, SpammerConfig};

/// The whole server list, and the new settings of the tools that are running right now.
#[derive(Default)]
pub struct Unsaved {
    pub servers: Vec<ServerConfig>,
    pub autopot: Option<AutopotConfig>,
    pub autobuff: Option<AutobuffConfig>,
    pub spammer: Option<SpammerConfig>,
}

impl Unsaved {
    pub fn servers(servers: Vec<ServerConfig>) -> Self {
        Self {
            servers,
            ..Self::default()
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
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        let earlier = waiting.take().unwrap_or_default();
        *waiting = Some(Unsaved {
            servers: unsaved.servers,
            autopot: unsaved.autopot.or(earlier.autopot),
            autobuff: unsaved.autobuff.or(earlier.autobuff),
            spammer: unsaved.spammer.or(earlier.spammer),
        });
    }

    /// Waits for the previous save to finish and takes what is left. Keep the guard until the
    /// edits are written and delivered.
    pub async fn next(&self) -> Option<(tokio::sync::MutexGuard<'_, ()>, Unsaved)> {
        let turn = self.writer.lock().await;
        let unsaved = self
            .waiting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()?;
        Some((turn, unsaved))
    }
}

#[cfg(test)]
mod tests {
    use futures::FutureExt;

    use super::*;

    fn unsaved(name: &str) -> Unsaved {
        Unsaved::servers(vec![ServerConfig::new(name, "/game/Ragexe.exe")])
    }

    #[test]
    fn a_burst_is_written_once_with_the_last_edit_of_each_tool() {
        let saves = Saves::default();
        let autopot = |hp_percent| AutopotConfig {
            hp_percent,
            ..Default::default()
        };
        saves.post(Unsaved {
            autopot: Some(autopot(10)),
            ..unsaved("first")
        });
        saves.post(Unsaved {
            autopot: Some(autopot(20)),
            ..unsaved("second")
        });
        saves.post(Unsaved {
            spammer: Some(SpammerConfig::default()),
            ..unsaved("third")
        });

        let (turn, taken) = saves.next().now_or_never().unwrap().unwrap();
        assert_eq!(taken.servers[0].name, "third");
        assert_eq!(taken.autopot.unwrap().hp_percent, 20);
        assert!(taken.spammer.is_some());
        drop(turn);
        assert!(saves.next().now_or_never().unwrap().is_none());
    }

    #[test]
    fn a_save_waits_for_the_one_before_it() {
        let saves = Saves::default();
        saves.post(unsaved("first"));
        let (turn, _) = saves.next().now_or_never().unwrap().unwrap();
        saves.post(unsaved("second"));
        assert!(saves.next().now_or_never().is_none());
        drop(turn);
        let (_turn, taken) = saves.next().now_or_never().unwrap().unwrap();
        assert_eq!(taken.servers[0].name, "second");
    }
}
