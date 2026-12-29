/// The automations that act on the client being played.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatTool {
    Autopot,
    Autobuff,
    Spammer,
}

impl CombatTool {
    pub fn id(self) -> &'static str {
        match self {
            Self::Autopot => "autopot",
            Self::Autobuff => "autobuff",
            Self::Spammer => "spammer",
        }
    }
}
