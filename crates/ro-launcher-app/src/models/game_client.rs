use super::memory::{MemoryAccess, ProfileMemory};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameClientStatus {
    Launching,
    Running,
    Stopping,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameClientSnapshot {
    pub client_id: String,
    pub server_id: String,
    pub server_name: String,
    pub status: GameClientStatus,
    pub pid: Option<u32>,
    pub memory_access: Option<MemoryAccess>,
    pub profile_memory: Option<ProfileMemory>,
}
