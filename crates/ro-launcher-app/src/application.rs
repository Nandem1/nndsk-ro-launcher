use std::sync::Arc;

use tokio::sync::Mutex as AsyncMutex;

use crate::storage::{ServerRepository, SettingsRepository, StorageNotices};
use crate::tools::autobuff::AutobuffHandle;
use crate::tools::autopot::AutopotHandle;
use crate::tools::input::InputGateway;
use crate::tools::installations::InstallationManager;
use crate::tools::launcher::CombatTools;
use crate::tools::memory_sessions::MemorySessionRegistry;
use crate::tools::presence::PresenceHandle;
use crate::tools::runner_sessions::{GameProcessHandle, RunnerSessionRegistry};
use crate::tools::spammer::SpammerHandle;
use crate::updater::UpdateLease;

/// Everything a running launcher owns. A host builds exactly one, under the instance guard, and
/// passes it to `api`; it never reaches the repositories, sessions or leases inside.
pub struct Application {
    pub(crate) game: GameProcessHandle,
    pub(crate) tool_lifecycle: Arc<AsyncMutex<()>>,
    pub(crate) autopot: AutopotHandle,
    pub(crate) autobuff: AutobuffHandle,
    pub(crate) spammer: SpammerHandle,
    pub(crate) input: InputGateway,
    pub(crate) presence: PresenceHandle,
    pub(crate) sessions: RunnerSessionRegistry,
    pub(crate) memory: MemorySessionRegistry,
    pub(crate) installations: InstallationManager,
    pub(crate) servers: ServerRepository,
    pub(crate) settings: SettingsRepository,
    pub(crate) notices: StorageNotices,
    pub(crate) updates: UpdateLease,
}

impl Application {
    /// `version` is the one the update channel compares against.
    pub fn new(version: impl Into<String>) -> Self {
        let memory = MemorySessionRegistry::new();
        Self {
            game: GameProcessHandle::new(),
            tool_lifecycle: Arc::new(AsyncMutex::new(())),
            autopot: AutopotHandle::new(memory.clone()),
            autobuff: AutobuffHandle::new(memory.clone()),
            spammer: SpammerHandle::new(),
            input: InputGateway::new(),
            presence: PresenceHandle::new(memory.clone()),
            sessions: RunnerSessionRegistry::new(),
            memory,
            installations: InstallationManager::default(),
            servers: ServerRepository::default(),
            settings: SettingsRepository,
            notices: StorageNotices::default(),
            updates: UpdateLease::new(version),
        }
    }

    pub(crate) fn combat_tools(&self) -> CombatTools<'_> {
        CombatTools {
            autopot: &self.autopot,
            autobuff: &self.autobuff,
            spammer: &self.spammer,
        }
    }

    /// Actual service shutdown belongs only to the host's exit event.
    pub async fn shutdown(&self) {
        self.installations.request_shutdown();
        self.presence.shutdown();
        let (autopot, autobuff, spammer) = tokio::join!(
            self.autopot.stop(),
            self.autobuff.stop(),
            self.spammer.stop()
        );
        for (scope, result) in [
            ("exit/autopot", autopot),
            ("exit/autobuff", autobuff),
            ("exit/spammer", spammer),
        ] {
            if let Err(error) = result {
                crate::utils::report(scope, error);
            }
        }
        for error in self.sessions.shutdown_all().await {
            crate::utils::report("exit/sessions", error);
        }
        self.installations.wait_for_shutdown().await;
        self.input.shutdown();
    }
}
