use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::Mutex as AsyncMutex;

use crate::storage::{ServerRepository, SettingsRepository, StorageNotices};
use crate::tools::input::InputGateway;
use crate::tools::installations::InstallationManager;
use crate::tools::launcher::CombatTools;
use crate::tools::memory_sessions::MemorySessionRegistry;
use crate::tools::prefix_store::KeptGame;
use crate::tools::presence::PresenceHandle;
use crate::tools::runner_sessions::{GameProcessHandle, RunnerSessionRegistry};
use crate::updater::UpdateLease;

/// Everything a running launcher owns. A host builds exactly one, under the instance guard, and
/// passes it to `api`; it never reaches the repositories, sessions or leases inside.
pub struct Application {
    pub(crate) game: GameProcessHandle,
    pub(crate) tool_lifecycle: Arc<AsyncMutex<()>>,
    pub(crate) combat: CombatTools,
    pub(crate) input: InputGateway,
    pub(crate) presence: PresenceHandle,
    pub(crate) sessions: RunnerSessionRegistry,
    pub(crate) memory: MemorySessionRegistry,
    pub(crate) installations: InstallationManager,
    pub(crate) servers: Arc<ServerRepository>,
    pub(crate) settings: SettingsRepository,
    pub(crate) notices: StorageNotices,
    pub(crate) updates: UpdateLease,
}

/// Every game the launcher knows of, looked up at the moment it matters.
pub(crate) struct GamesOnDisk {
    servers: Arc<ServerRepository>,
    installations: InstallationManager,
}

impl GamesOnDisk {
    pub(crate) fn list(&self) -> Result<Vec<KeptGame>, String> {
        let mut games = Vec::new();
        for server in self.servers.list(&StorageNotices::default())? {
            let files = [Some(server.executable_path), server.patcher_path];
            games.extend(files.into_iter().flatten().map(|path| KeptGame {
                name: server.name.clone(),
                path: path.into(),
            }));
        }
        for draft in self.installations.list()? {
            // Without a folder there is nothing to lose, only a draft that never ran.
            let folder = draft.destination_path.map(PathBuf::from);
            games.extend(folder.filter(|path| path.exists()).map(|path| KeptGame {
                name: draft.name,
                path,
            }));
        }
        Ok(games)
    }
}

impl Application {
    pub(crate) fn games_on_disk(&self) -> GamesOnDisk {
        GamesOnDisk {
            servers: self.servers.clone(),
            installations: self.installations.clone(),
        }
    }

    /// `version` is the one the update channel compares against.
    pub fn new(version: impl Into<String>) -> Self {
        let memory = MemorySessionRegistry::new();
        Self {
            game: GameProcessHandle::new(),
            tool_lifecycle: Arc::new(AsyncMutex::new(())),
            combat: CombatTools::new(&memory),
            input: InputGateway::new(),
            presence: PresenceHandle::new(memory.clone()),
            sessions: RunnerSessionRegistry::new(),
            memory,
            installations: InstallationManager::default(),
            servers: Arc::default(),
            settings: SettingsRepository,
            notices: StorageNotices::default(),
            updates: UpdateLease::new(version),
        }
    }

    /// Actual service shutdown belongs only to the host's exit event.
    pub async fn shutdown(&self) {
        self.installations.request_shutdown();
        self.presence.shutdown();
        for (tool, error) in self.combat.stop_all().await {
            crate::utils::report(&format!("exit/{}", tool.id()), error);
        }
        for error in self.sessions.shutdown_all().await {
            crate::utils::report("exit/sessions", error);
        }
        self.installations.wait_for_shutdown().await;
        self.input.shutdown();
    }
}
