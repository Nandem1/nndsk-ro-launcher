use ro_tools_linux::ProcessIdentity;

use crate::models::combat::CombatTool;
use crate::tools::autobuff::AutobuffHandle;
use crate::tools::autopot::AutopotHandle;
use crate::tools::memory_sessions::MemorySessionRegistry;
use crate::tools::spammer::SpammerHandle;

/// Every tool that acts on a running client and must not outlive the last one. The methods take
/// the struct apart without `..`: a new tool does not compile until each of them covers it.
#[derive(Clone)]
pub struct CombatTools {
    pub autopot: AutopotHandle,
    pub autobuff: AutobuffHandle,
    pub spammer: SpammerHandle,
}

impl CombatTools {
    pub fn new(memory: &MemorySessionRegistry) -> Self {
        Self {
            autopot: AutopotHandle::new(memory.clone()),
            autobuff: AutobuffHandle::new(memory.clone()),
            spammer: SpammerHandle::new(),
        }
    }

    /// Stops them all at once; one that fails does not keep the others running.
    pub async fn stop_all(&self) -> Vec<(CombatTool, String)> {
        let Self {
            autopot,
            autobuff,
            spammer,
        } = self;
        let (autopot, autobuff, spammer) =
            tokio::join!(autopot.stop(), autobuff.stop(), spammer.stop());
        [
            (CombatTool::Autopot, autopot),
            (CombatTool::Autobuff, autobuff),
            (CombatTool::Spammer, spammer),
        ]
        .into_iter()
        .filter_map(|(tool, result)| Some((tool, result.err()?)))
        .collect()
    }

    pub async fn running(&self) -> Vec<CombatTool> {
        let Self {
            autopot,
            autobuff,
            spammer,
        } = self;
        [
            (CombatTool::Autopot, autopot.is_running().await),
            (CombatTool::Autobuff, autobuff.is_running().await),
            (CombatTool::Spammer, spammer.is_running().await),
        ]
        .into_iter()
        .filter_map(|(tool, running)| running.then_some(tool))
        .collect()
    }

    /// The game restarted itself as another process. Only the tools that read its memory follow it.
    pub fn handoff(&self, replacement: ProcessIdentity) {
        let Self {
            autopot,
            autobuff,
            spammer: _,
        } = self;
        autopot.handoff(replacement);
        autobuff.handoff(replacement);
    }
}
