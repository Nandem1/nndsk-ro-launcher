//! What the launcher keeps on this disk: its Wine environments and how much they take.

/// How an environment relates to what the player has configured now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnvironmentUse {
    /// The one its server opens with.
    Current,
    /// Made by the same kind of runner its server uses. Telling whether it is this exact one would
    /// mean running it.
    MaybeCurrent,
    /// Its server uses another runner now.
    Previous,
    /// Its server is no longer in the list.
    Orphan,
    /// It belongs to a game that is being installed.
    Installation,
    /// The one older versions used for every server.
    Shared,
    /// Made before the launcher wrote down which runner made each environment.
    Legacy,
    /// The copy kept while an environment is rebuilt.
    Backup,
    /// Its preparation did not finish.
    Unfinished,
    /// There is no proof of what it is, and why.
    Unverified(String),
}

#[derive(Debug, Clone)]
pub struct StoredEnvironment {
    pub path: String,
    /// The server or installation it belongs to, if it still exists.
    pub owner: Option<String>,
    pub runner: Option<String>,
    pub usage: EnvironmentUse,
    /// A game lives inside, not only what Wine needs.
    pub holds_game: bool,
    /// When its folder last changed. It is not when it was last played.
    pub modified: Option<chrono::NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskSize {
    pub bytes: u64,
    /// The part no environment measured before it already counted.
    pub added: u64,
    /// Whether everything could be read. Otherwise it takes at least this much.
    pub complete: bool,
}
